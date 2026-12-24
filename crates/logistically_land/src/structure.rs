//! Bridges and tunnels: stretches of an alignment where the track leaves the ground.
//!
//! The survey chooses them for itself. Where the formation would stand higher above the
//! ground than an embankment is worth, or anywhere over water, the line goes on a timber
//! trestle; where it would lie deeper than a cutting is worth, it goes into a tunnel. The
//! thresholds and limits are in [`Rules`]. The earthworks leave the ground alone under a
//! trestle and above a tunnel: an embankment ends in a slope that runs out under the
//! first bents, and a cutting ends in a face where the portal stands.
use crate::{alignment::Segment, rules::Rules, terrain::Terrain};
use glam::DVec2;
use logistically_core::SEA_LEVEL;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum StructureKind {
    /// A timber trestle: a deck on bents standing on the ground, or on the bed of the
    /// water it crosses.
    Trestle,
    /// A bore through the ground, with a portal where it meets a cutting.
    Tunnel,
}

/// One bridge or tunnel on an edge.
#[derive(Clone, Copy, PartialEq, Debug)]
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
}

impl Structure {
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
            (ground - segment.height_at(s), ground < SEA_LEVEL)
        })
        .collect();
    let kind_at = |i: usize| -> Option<StructureKind> {
        let (over, water) = samples[i];
        if water || -over > rules.trestle_above {
            Some(StructureKind::Trestle)
        } else if over > rules.tunnel_below {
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
        let structure = Structure { kind, from, to, height: 0.0, mean_height: 0.0, water };
        runs.push((structure, first, last));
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
            run.water || run.length() >= rules.min_structure || beyond_earthworks
        })
        .collect()
}

/// A gap between two trestles is decked over only if the ground in it stays at least
/// this far below the formation; between two tunnels, bored through only if it stays
/// this far above.
const GAP_CLEARANCE: f32 = 1.0;
const GAP_COVER: f32 = 6.0;

/// Fills in a structure's heights from the ground along it.
fn measure(terrain: &Terrain, segment: &Segment, mut structure: Structure) -> Structure {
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
