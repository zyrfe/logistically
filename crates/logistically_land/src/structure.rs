//! Bridges and tunnels: stretches of an alignment where the track leaves the ground.
//!
//! The survey chooses them for itself. Where the formation would stand higher above the
//! ground than an embankment is worth, or anywhere over water, the line goes on a timber
//! trestle; where it would lie deeper than a cutting is worth, it goes into a tunnel. The
//! thresholds and limits are in [`Rules`]. The earthworks leave the ground alone under a
//! trestle and above a tunnel: an embankment ends in a slope that runs out under the
//! first bents, and a cutting ends in a face where the portal stands.
//!
//! In a project worked by gangs the survey's choice is only the first word: the line may be
//! carried on masonry, iron or, later, steel and concrete instead ([`Design`]), or on a bank
//! after all. See [`crate::choices`].
use serde::{Deserialize, Serialize};
use crate::{alignment::Segment, gangs::ManHours, geology::Geology, practice::Bill, rules::{Labour, Rules}, terrain::Terrain};
use glam::DVec2;
use logistically_core::{GameTime, SEA_LEVEL};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum StructureKind {
    /// A bridge of any kind: a deck standing on the ground, or on the bed of the water it
    /// crosses. A timber trestle unless its [`Design`] says otherwise.
    Trestle,
    /// A bore through the ground, with a portal where it meets a cutting.
    Tunnel,
}

/// What a bridge is made of. Means nothing for a tunnel.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub enum Design {
    /// A trestle on framed bents.
    #[default]
    Timber,
    /// A viaduct of stone arches.
    Masonry,
    /// Trusses or girders on iron piers, on masonry footings.
    Iron,
    Steel,
    /// Arches or beams of reinforced concrete.
    Concrete,
}

impl Design {
    pub const ALL: [Design; 5] = [Design::Timber, Design::Masonry, Design::Iron, Design::Steel, Design::Concrete];

    pub fn name(self) -> &'static str {
        match self {
            Design::Timber => "Timber trestle",
            Design::Masonry => "Masonry viaduct",
            Design::Iron => "Iron bridge",
            Design::Steel => "Steel bridge",
            Design::Concrete => "Concrete viaduct",
        }
    }
}

/// One bridge or tunnel on an edge.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Structure {
    pub kind: StructureKind,
    /// Where it starts and ends, in metres from the A end of the segment it is on.
    pub from: f64,
    pub to: f64,
    /// For a trestle, the greatest height of the formation above the ground beneath it
    /// (the bed, under water); for a tunnel, the greatest depth of ground above the
    /// formation. As surveyed.
    pub height: f32,
    /// The same, averaged along it: what timber and work are reckoned on.
    pub mean_height: f32,
    /// Whether any of it crosses water.
    pub water: bool,
    pub design: Design,
    /// Working shafts sunk to a tunnel, evenly spaced. Each gives two more faces to drive
    /// from.
    pub shafts: u8,
    /// Whether a tunnel gets portals of masonry at its ends, as one planned for gangs does.
    pub portals: bool,
    /// How much of a tunnel lies in earth and not in rock, 0 to 1.
    pub soft: f32,
    /// When the line it is on opened, and when it was last renewed.
    pub built: Option<GameTime>,
    pub renewed: Option<GameTime>,
}

impl Structure {
    /// One with no heights yet; a bridge is a timber trestle.
    pub fn new(kind: StructureKind, (from, to): (f64, f64), water: bool) -> Self {
        Self {
            kind,
            from,
            to,
            height: 0.0,
            mean_height: 0.0,
            water,
            design: Design::Timber,
            shafts: 0,
            portals: false,
            soft: 0.0,
            built: None,
            renewed: None,
        }
    }

    /// Where its shafts are, in metres along the segment.
    pub fn shafts_at(&self) -> impl Iterator<Item = f64> + use<> {
        let (from, length, count) = (self.from, self.to - self.from, self.shafts);
        (1..=count).map(move |k| from + length * f64::from(k) / f64::from(count + 1))
    }

    pub fn length(&self) -> f64 {
        self.to - self.from
    }

    /// Whether a distance along the segment lies inside it, ends excluded.
    pub fn contains(&self, s: f64) -> bool {
        s > self.from && s < self.to
    }

    /// Whether a distance along a segment of `length` lies on it. An end of it that is
    /// an end of the segment is on it: the track there is at a node in mid-air or deep
    /// underground, not on the ground. An end part-way along, where it meets a bank or a
    /// cutting, is not.
    pub fn covers(&self, s: f64, length: f64) -> bool {
        const EPS: f64 = 1e-6;
        let after_start = s > self.from || (self.from <= EPS && s >= self.from - EPS);
        let before_end = s < self.to || (self.to >= length - EPS && s <= self.to + EPS);
        after_start && before_end
    }

    /// How much of the stretch from `a` to `b` it covers.
    pub fn overlap(&self, a: f64, b: f64) -> f64 {
        (b.min(self.to) - a.max(self.from)).max(0.0)
    }

    /// The same structure on the part of its segment that starts `offset` metres along.
    pub fn shifted(&self, offset: f64) -> Structure {
        Structure { from: self.from - offset, to: self.to - offset, ..*self }
    }
}

/// One trestle bent, for drawing: a frame standing on the ground and carrying the deck.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bent {
    /// Metres from the edge's A end.
    pub at: f64,
    pub position: DVec2,
    /// The heading of the track there; the bent stands across it.
    pub heading: f64,
    /// The height of the formation on the deck, and of the ground it stands on (the bed,
    /// under water). Draw it `deck - ground` tall.
    pub deck: f32,
    pub ground: f32,
}

impl Bent {
    pub fn height(&self) -> f32 {
        (self.deck - self.ground).max(0.0)
    }
}

/// One tunnel portal, for drawing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Portal {
    /// Metres from the edge's A end.
    pub at: f64,
    pub position: DVec2,
    /// The heading a train runs on leaving the tunnel here: the portal faces this way.
    pub facing: f64,
    /// The height of the formation at the portal.
    pub height: f32,
}

/// Samples along the centreline this far apart, in metres, when choosing structures.
const STEP: f64 = 2.0;

/// The bridges and tunnels a segment needs where it runs over or through the ground as
/// it is now, in order along it. The heights in `rules` choose them: see the module
/// notes. Runs of the same kind with a short gap between become one; a dry run shorter
/// than [`Rules::min_structure`] is left to the earthworks if they can manage it.
pub fn plan(terrain: &Terrain, segment: &Segment, rules: &Rules) -> Vec<Structure> {
    let usual = Look { bank: rules.trestle_above, cutting: rules.tunnel_below, shortest: rules.min_structure };
    plan_for(terrain, segment, rules, usual, &[], false)
}

/// Where to look for a bridge or a tunnel: at banks higher and cuttings deeper than these,
/// in metres, and at least so long.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub bank: f32,
    pub cutting: f32,
    pub shortest: f64,
}

/// As [`plan`], looking elsewhere for them, and with water besides the sea's to be bridged
/// at some stretches. With `ends`, a short run that comes to an end of the segment is kept,
/// since it may run on beyond.
pub(crate) fn plan_for(
    terrain: &Terrain,
    segment: &Segment,
    rules: &Rules,
    look: Look,
    waters: &[(f64, f64)],
    ends: bool,
) -> Vec<Structure> {
    let length = segment.length;
    if length <= 0.0 {
        return Vec::new();
    }
    let count = (length / STEP).ceil().max(1.0) as usize;
    let ds = length / count as f64;
    // How far the ground stands above the formation at each sample, and whether it is
    // under water.
    let samples: Vec<(f32, bool)> = (0..=count)
        .map(|i| {
            let s = i as f64 * ds;
            let p = segment.point(s);
            let ground = terrain.height_at(p.x, p.y);
            let over = ground - segment.height_at(s);
            // A river may run over a tunnel; the sea is never tunnelled under.
            let river = || over <= look.cutting && terrain.water_over(p.x, p.y, ground).is_some();
            (over, ground < SEA_LEVEL || river() || (over <= 0.0 && waters.iter().any(|w| s >= w.0 && s <= w.1)))
        })
        .collect();
    let kind_at = |i: usize| -> Option<StructureKind> {
        let (over, water) = samples[i];
        if water || -over > look.bank {
            Some(StructureKind::Trestle)
        } else if over > look.cutting {
            Some(StructureKind::Tunnel)
        } else {
            None
        }
    };

    // Runs of samples that need the same kind of structure.
    let mut runs: Vec<(Structure, usize, usize)> = Vec::new();
    let mut i = 0;
    while i <= count {
        let Some(kind) = kind_at(i) else {
            i += 1;
            continue;
        };
        let first = i;
        let mut water = false;
        while i <= count && kind_at(i) == Some(kind) {
            water |= samples[i].1;
            i += 1;
        }
        let last = i - 1;
        let from = if first == 0 { 0.0 } else { (first as f64 - 0.5) * ds };
        let to = if last == count { length } else { (last as f64 + 0.5) * ds };
        runs.push((Structure::new(kind, (from, to), water), first, last));
    }

    // A crossing of water runs onto dry ground a little way each side, so that its
    // abutments stand clear of the bank.
    for k in 0..runs.len() {
        let (run, _, _) = runs[k];
        if !run.water {
            continue;
        }
        let low = if k > 0 { runs[k - 1].0.to } else { 0.0 };
        let high = if k + 1 < runs.len() { runs[k + 1].0.from } else { length };
        runs[k].0.from = (run.from - rules.water_margin).max(low);
        runs[k].0.to = (run.to + rules.water_margin).min(high);
    }

    // Short gaps between two of a kind are carried over or bored through, as long as the
    // ground in the gap stays clear of the deck, or deep enough over the bore.
    let mut merged: Vec<(Structure, usize, usize)> = Vec::new();
    for (run, first, last) in runs {
        if let Some((prev, _, prev_last)) = merged.last_mut()
            && prev.kind == run.kind
            && run.from - prev.to < rules.structure_gap
        {
            let gap = &samples[*prev_last + 1..first];
            let clear = match run.kind {
                StructureKind::Trestle => gap.iter().all(|&(over, _)| over < -GAP_CLEARANCE),
                StructureKind::Tunnel => gap.iter().all(|&(over, _)| over > GAP_COVER),
            };
            if clear {
                prev.to = run.to;
                prev.water |= run.water;
                *prev_last = last;
                continue;
            }
        }
        merged.push((run, first, last));
    }

    // A short one is left to the earthworks, unless they could not do it.
    merged
        .into_iter()
        .map(|(run, _, _)| measure(terrain, segment, run))
        .filter(|run| {
            let beyond_earthworks = match run.kind {
                StructureKind::Trestle => run.height > rules.max_fill,
                StructureKind::Tunnel => run.height > rules.max_cut,
            };
            let at_end = ends && (run.from <= 1e-6 || run.to >= length - 1e-6);
            run.water || run.length() >= look.shortest || beyond_earthworks || at_end
        })
        .collect()
}

/// A gap between two trestles is decked over only if the ground in it stays at least
/// this far below the formation; between two tunnels, bored through only if it stays
/// this far above.
const GAP_CLEARANCE: f32 = 1.0;
const GAP_COVER: f32 = 6.0;

/// Fills in a structure's heights from the ground along it.
pub(crate) fn measure(terrain: &Terrain, segment: &Segment, mut structure: Structure) -> Structure {
    let steps = (structure.length() / STEP).ceil().max(1.0) as usize;
    let (mut most, mut sum) = (0.0f32, 0.0f64);
    for i in 0..=steps {
        let s = structure.from + structure.length() * i as f64 / steps as f64;
        let p = segment.point(s);
        let over = terrain.height_at(p.x, p.y) - segment.height_at(s);
        let height = match structure.kind {
            StructureKind::Trestle => -over,
            StructureKind::Tunnel => over,
        }
        .max(0.0);
        most = most.max(height);
        sum += f64::from(height);
    }
    structure.height = most;
    structure.mean_height = (sum / (steps + 1) as f64) as f32;
    structure
}

/// How much of a tunnel lies in earth: where bedrock is lower than the crown of the bore.
pub(crate) fn soft_share(terrain: &Terrain, geology: &Geology, segment: &Segment, structure: &Structure) -> f32 {
    /// Metres from the formation to the crown.
    const CROWN: f32 = 6.5;
    let steps = (structure.length() / 20.0).ceil().max(1.0) as usize;
    let mut strata = geology.reader(terrain);
    let soft = (0..=steps).filter(|i| {
        let s = structure.from + structure.length() * *i as f64 / steps as f64;
        let p = segment.point(s);
        strata.surface(p.x, p.y).1 < segment.height_at(s) + CROWN
    });
    soft.count() as f32 / (steps + 1) as f32
}

/// What driving the tunnels in a stretch of an edge takes.
#[derive(Clone, Copy, Default)]
pub(crate) struct Boring {
    /// Cubic metres of rock taken out.
    pub spoil: f64,
    pub dollars: f64,
    /// Hours for a bare crew.
    pub hours: f64,
    /// Man-hours for gangs, with the tools of 1870.
    pub work: ManHours,
    pub bill: Bill,
}

/// What driving the tunnels takes in a stretch of an edge `length` metres long. Gangs line
/// them where the ground is soft, build portals and sink shafts as well; bare crews keep to
/// the plain rate a metre.
pub(crate) fn boring(rules: &Rules, structures: &[Structure], length: f64, (a, b): (f64, f64)) -> Boring {
    let mut out = Boring::default();
    for st in structures.iter().filter(|st| st.kind == StructureKind::Tunnel) {
        let metres = st.overlap(a, b);
        if metres <= 0.0 {
            continue;
        }
        let rates = rules.structure_rates(st);
        out.spoil += rates.bore * metres;
        out.dollars += rates.dollars * metres;
        out.hours += rates.hours * metres;
        if let Some(labour) = &rules.labour {
            out.work.tunnels += labour.tunnel_man_hours * metres;
            let (extra, spoil) = beyond_the_metre(rules, st, length, (a, b));
            out.spoil += spoil;
            out.dollars += extra.dollars;
            out.work.add(&extra.work);
            out.bill.add(&extra);
        }
    }
    out
}

/// What of a tunnel's portals, shafts and lining in soft ground falls in a stretch, and the
/// rock out of the shafts.
fn beyond_the_metre(rules: &Rules, st: &Structure, length: f64, (a, b): (f64, f64)) -> (Bill, f64) {
    let p = &rules.practice;
    let soft = st.overlap(a, b) * f64::from(st.soft);
    let mut bill = p.in_stone(&p.ashlar, p.soft_stone * soft);
    bill.dollars += p.soft_dollars * soft;
    bill.work.tunnels += p.soft_hours * soft;
    // An end at a node may carry on into the next edge: no portal is counted there.
    let ends = u32::from(st.from > 1e-6 && st.from >= a && st.from < b)
        + u32::from(st.to < length - 1e-6 && st.to > a && st.to <= b);
    bill.add(&p.in_stone(&p.ashlar, p.portal_stone).scaled(if st.portals { f64::from(ends) } else { 0.0 }));
    let shafts = st.shafts_at().filter(|s| *s >= a && *s < b).count() as f64;
    let sunk = shafts * f64::from(st.mean_height);
    bill.dollars += p.shaft_dollars * sunk;
    bill.work.tunnels += p.shaft_hours * sunk;
    (bill, p.shaft_area * sunk)
}

/// The whole of a structure, supplies paid for: what appraisals price it at.
pub(crate) fn whole_bill(rules: &Rules, labour: &Labour, st: &Structure, length: f64) -> Bill {
    match st.kind {
        StructureKind::Tunnel => {
            let bored = boring(rules, std::slice::from_ref(st), length, (st.from, st.to));
            Bill { dollars: bored.dollars, work: bored.work, materials: bored.bill.materials }
        }
        StructureKind::Trestle => {
            let rates = rules.structure_rates(st);
            let by_train = if !rules.supply_materials {
                0.0
            } else if st.design == Design::Timber {
                rates.timber * rules.timber_price
            } else {
                rates.stone * rules.practice.stone_price(st.design) + rates.iron * rules.practice.iron_price(st.design)
            };
            let mut bill = Bill { dollars: rates.dollars + by_train, work: labour.structure_work(rules, st), ..Bill::default() };
            (bill.materials.timber, bill.materials.stone, bill.materials.iron) = (rates.timber, rates.stone, rates.iron);
            bill.scaled(st.length())
        }
    }
}

/// Whether any structure in `structures` lies within `margin` metres of `s`.
pub fn near(structures: &[Structure], s: f64, margin: f64) -> bool {
    structures.iter().any(|st| s > st.from - margin && s < st.to + margin)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ground at 100 m with a profile along x, and a level line at 100 m along it.
    fn ground(profile: impl Fn(f64) -> f32) -> (Terrain, Segment) {
        let mut terrain = Terrain::new(1);
        for iz in -40..=40 {
            for ix in -10..=520 {
                terrain.set_sample(ix, iz, 100.0 + profile(f64::from(ix) * 2.0));
            }
        }
        let segment = Segment::straight(DVec2::new(0.0, 0.0), DVec2::new(1000.0, 0.0)).with_heights(100.0, 100.0);
        (terrain, segment)
    }

    #[test]
    fn a_deep_valley_gets_a_trestle_and_a_high_ridge_a_tunnel() {
        let rules = Rules::default();
        let (terrain, segment) = ground(|x| {
            if (200.0..300.0).contains(&x) {
                -30.0
            } else if (600.0..800.0).contains(&x) {
                40.0
            } else {
                0.0
            }
        });
        let found = plan(&terrain, &segment, &rules);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].kind, StructureKind::Trestle);
        assert!((found[0].from - 200.0).abs() < 3.0 && (found[0].to - 300.0).abs() < 3.0);
        assert!((found[0].height - 30.0).abs() < 0.1);
        assert!(!found[0].water);
        assert_eq!(found[1].kind, StructureKind::Tunnel);
        assert!((found[1].from - 600.0).abs() < 3.0 && (found[1].to - 800.0).abs() < 3.0);
    }

    #[test]
    fn water_is_always_bridged_and_the_bridge_reaches_dry_ground() {
        let rules = Rules::default();
        // A shallow creek, well below the trestle height, but wet.
        let (terrain, segment) = ground(|x| if (500.0..520.0).contains(&x) { -102.0 } else { 0.0 });
        let found = plan(&terrain, &segment, &rules);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].water);
        assert!(found[0].from < 500.0 - rules.water_margin + 2.0);
        assert!(found[0].to > 520.0 + rules.water_margin - 2.0);
    }

    #[test]
    fn a_short_gap_between_two_trestles_is_decked_over() {
        let rules = Rules::default();
        let (terrain, segment) = ground(|x| {
            if (200.0..300.0).contains(&x) || (320.0..400.0).contains(&x) {
                -30.0
            } else if (300.0..320.0).contains(&x) {
                -8.0
            } else {
                0.0
            }
        });
        let found = plan(&terrain, &segment, &rules);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].to - 400.0).abs() < 3.0);
    }
}
