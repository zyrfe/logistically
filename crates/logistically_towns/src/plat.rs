//! Platting: laying out streets, blocks and lots around a station, the way railway
//! townsite companies did, and checking each lot against the ground.
//!
//! The three plans follow John C. Hudson's survey of railway towns on the northern
//! plains (*Plains Country Towns*, 1985):
//!
//! - **T-town** ([`PlatPlan::TTown`]): the main street runs away from the track at a
//!   right angle and ends at the depot, which closes the view like the bar of a T.
//!   The Great Northern and Soo Line platted hundreds like this.
//! - **Orthogonal** ([`PlatPlan::Orthogonal`]): the main street runs beside the track,
//!   with business lots looking across the right-of-way at the depot. The town starts
//!   on one side; the far side is platted later, the proverbial "other side of the
//!   tracks".
//! - **Symmetric** ([`PlatPlan::Symmetric`]): the track runs down the middle of the
//!   town with business streets facing it from both sides, a plan the Illinois Central
//!   used through Illinois.
//!
//! All three share the same parts: a railway right-of-way 100 ft each side of the
//! centreline, kept by the railway, with station grounds at the depot and trackside
//! lots for warehouses and elevators ("elevator row"); square blocks of about 300 ft
//! between 80 ft streets; and in each block two rows of 25 ft lots back to back
//! across an alley. Blocks are numbered in rings outward from the station; a new
//! townsite is platted with its first rings and grows by platting the next ring as an
//! addition.
//!
//! Company towns and camps are laid out more simply as rows of identical lots
//! ([`plat_rows`]), the way mining companies built "company row".
use crate::geom::{Footprint, P2, SiteFrame};
use crate::plot::{Frontage, Zone};
use crate::tuning as t;
use serde::{Deserialize, Serialize};
use logistically_core::Ground;

/// The historical plan a townsite is platted to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum PlatPlan {
    TTown,
    Orthogonal,
    Symmetric,
}

/// A lot the surveyor accepted, before it becomes a [`crate::Plot`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LotSpec {
    pub footprint: Footprint,
    pub frontage: Frontage,
    pub zone: Zone,
    pub slope: f64,
    /// Metres along the street grid to the station.
    pub walk_to_station: f64,
    pub siding_access: bool,
}

/// What a survey laid out and what it had to leave out.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct PlatOutcome {
    pub lots: Vec<LotSpec>,
    pub rejected_water: u32,
    pub rejected_slope: u32,
}

impl PlatOutcome {
    fn merge(&mut self, other: PlatOutcome) {
        self.lots.extend(other.lots);
        self.rejected_water += other.rejected_water;
        self.rejected_slope += other.rejected_slope;
    }
}

/// Why a lot was left out of the plat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unbuildable {
    Water,
    TooSteep,
}

/// Checks a footprint against the ground and returns its steepest slope, or why it
/// cannot be built on. Samples the corners and the centre: coarse, but a lot is small.
pub fn survey_lot(fp: &Footprint, ground: &dyn Ground) -> Result<f64, Unbuildable> {
    let corners = fp.corners();
    let points = [corners[0], corners[1], corners[2], corners[3], fp.centre];
    if points.iter().any(|p| ground.is_water(p.x, p.z)) {
        return Err(Unbuildable::Water);
    }
    let heights: Vec<f64> = points
        .iter()
        .map(|p| f64::from(ground.height(p.x, p.z)))
        .collect();
    let mut slope = f64::from(ground.slope(fp.centre.x, fp.centre.z, t::SLOPE_SAMPLE_SPAN));
    for a in 0..5 {
        for b in (a + 1)..5 {
            let run = points[a].distance(points[b]);
            if run > 1e-6 {
                slope = slope.max((heights[a] - heights[b]).abs() / run);
            }
        }
    }
    if !slope.is_finite() || slope > t::MAX_LOT_SLOPE {
        return Err(Unbuildable::TooSteep);
    }
    Ok(slope)
}

const PITCH: f64 = t::BLOCK_SIDE + t::STREET_WIDTH;

/// Ring of an along-track block index: 0 and -1 are the blocks either side of the
/// station (or of the main street, in a T-town).
fn ring_along(i: i32) -> u32 {
    if i >= 0 { i as u32 } else { (-i - 1) as u32 }
}

/// Start of block `i` along the track.
fn block_u0(plan: PlatPlan, i: i32) -> f64 {
    let i = f64::from(i);
    match plan {
        // Streets on multiples of the pitch, so the main street is at u = 0.
        PlatPlan::TTown => i * PITCH + t::STREET_WIDTH / 2.0,
        // Streets on half pitches, so block 0 sits square in front of the depot.
        PlatPlan::Orthogonal | PlatPlan::Symmetric => (i - 0.5) * PITCH + t::STREET_WIDTH / 2.0,
    }
}

/// Start of block `k` across the track, measured away from it on either side.
fn block_v0(k: u32) -> f64 {
    t::ROW_HALF_WIDTH + t::STREET_WIDTH + f64::from(k) * PITCH
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Block {
    i: i32,
    side: i32,
    k: u32,
}

/// The blocks a plan adds when ring `ring` is platted.
fn blocks_in_ring(plan: PlatPlan, ring: u32) -> Vec<Block> {
    let r = ring as i32;
    let mut out = Vec::new();
    for side in [1, -1] {
        // Which rings of this side this addition covers.
        let covers = |block_ring: u32| match (plan, side) {
            (PlatPlan::Orthogonal, -1) if ring < t::ORTHOGONAL_FAR_SIDE_RING => false,
            // The first far-side addition catches up all the inner rings at once.
            (PlatPlan::Orthogonal, -1) if ring == t::ORTHOGONAL_FAR_SIDE_RING => {
                block_ring <= ring
            }
            _ => block_ring == ring,
        };
        for i in -(r + 1)..=r {
            for k in 0..=ring {
                if covers(ring_along(i).max(k)) {
                    out.push(Block { i, side, k });
                }
            }
        }
    }
    out
}

fn is_main_street(plan: PlatPlan, block: Block, toward_low: bool) -> bool {
    match plan {
        // Lots face streets that cross the track; the main street is at u = 0, faced
        // by the low row of block 0 and the high row of block -1.
        PlatPlan::TTown => (block.i == 0 && toward_low) || (block.i == -1 && !toward_low),
        // Lots face streets parallel to the track; the front street is the main street.
        PlatPlan::Orthogonal => block.k == 0 && block.side == 1 && toward_low,
        PlatPlan::Symmetric => block.k == 0 && toward_low,
    }
}

fn is_civic_block(plan: PlatPlan, block: Block) -> bool {
    match plan {
        PlatPlan::TTown => block == Block { i: 1, side: 1, k: 0 },
        PlatPlan::Orthogonal | PlatPlan::Symmetric => block == Block { i: 0, side: 1, k: 1 },
    }
}

/// Lays out one ring of blocks and the trackside lots alongside it.
pub fn plat_ring(plan: PlatPlan, frame: &SiteFrame, ring: u32, ground: &dyn Ground) -> PlatOutcome {
    let mut out = PlatOutcome::default();
    for block in blocks_in_ring(plan, ring) {
        out.merge(plat_block(plan, frame, block, ground));
    }
    out.merge(plat_trackside(plan, frame, ring, ground));
    out
}

fn plat_block(plan: PlatPlan, frame: &SiteFrame, block: Block, ground: &dyn Ground) -> PlatOutcome {
    let mut out = PlatOutcome::default();
    let depth = (t::BLOCK_SIDE - t::ALLEY_WIDTH) / 2.0;
    let per_row = (t::BLOCK_SIDE / t::LOT_FRONTAGE).floor() as usize;
    let u0 = block_u0(plan, block.i);
    let v0 = block_v0(block.k);
    let s = f64::from(block.side);
    let block_ring = ring_along(block.i).max(block.k);
    let mut civic_left = if is_civic_block(plan, block) { t::CIVIC_LOTS } else { 0 };
    for toward_low in [true, false] {
        for n in 0..per_row {
            let along_row = (n as f64 + 0.5) * t::LOT_FRONTAGE;
            // (u, v) of the lot centre and its facing, in the site frame.
            let (u, v, fu, fv) = match plan {
                PlatPlan::TTown => {
                    let v = s * (v0 + along_row);
                    if toward_low {
                        (u0 + depth / 2.0, v, -1.0, 0.0)
                    } else {
                        (u0 + t::BLOCK_SIDE - depth / 2.0, v, 1.0, 0.0)
                    }
                }
                PlatPlan::Orthogonal | PlatPlan::Symmetric => {
                    let u = u0 + along_row;
                    if toward_low {
                        (u, s * (v0 + depth / 2.0), 0.0, -s)
                    } else {
                        (u, s * (v0 + t::BLOCK_SIDE - depth / 2.0), 0.0, s)
                    }
                }
            };
            let footprint = Footprint {
                centre: frame.to_world(u, v),
                facing: frame.dir_to_world(fu, fv),
                frontage: t::LOT_FRONTAGE,
                depth,
            };
            let main = is_main_street(plan, block, toward_low);
            let zone = if main && block_ring <= 1 {
                Zone::Commercial
            } else if civic_left > 0 && !main {
                civic_left -= 1;
                Zone::Civic
            } else {
                Zone::Residential
            };
            let walk = (u + fu * depth / 2.0).abs() + (v + fv * depth / 2.0).abs();
            let frontage = if main { Frontage::MainStreet } else { Frontage::SideStreet };
            push_if_buildable(&mut out, footprint, frontage, zone, walk, false, ground);
        }
    }
    out
}

/// Trackside lots on the right-of-way for the along-track extent of a ring, both sides
/// of the track, leaving the station grounds clear.
fn plat_trackside(plan: PlatPlan, frame: &SiteFrame, ring: u32, ground: &dyn Ground) -> PlatOutcome {
    let mut out = PlatOutcome::default();
    let depth = t::ROW_HALF_WIDTH - t::TRACK_CLEARANCE;
    let r = ring as i32;
    for i in [r, -r - 1] {
        // The along-track span of this ring, street centreline to street centreline.
        let start = block_u0(plan, i) - t::STREET_WIDTH / 2.0;
        let (lo, hi) = if i >= 0 {
            (start.max(t::STATION_GROUNDS_HALF_LENGTH), start + PITCH)
        } else {
            (start, (start + PITCH).min(-t::STATION_GROUNDS_HALF_LENGTH))
        };
        let count = ((hi - lo) / t::TRACKSIDE_LOT_FRONTAGE).floor().max(0.0) as usize;
        for side in [1.0, -1.0] {
            for n in 0..count {
                let u = lo + (n as f64 + 0.5) * t::TRACKSIDE_LOT_FRONTAGE;
                let v = side * (t::TRACK_CLEARANCE + depth / 2.0);
                let footprint = Footprint {
                    centre: frame.to_world(u, v),
                    facing: frame.dir_to_world(0.0, -side),
                    frontage: t::TRACKSIDE_LOT_FRONTAGE,
                    depth,
                };
                let walk = u.abs() + t::TRACK_CLEARANCE;
                push_if_buildable(&mut out, footprint, Frontage::Track, Zone::Industrial, walk, true, ground);
            }
        }
    }
    out
}

fn push_if_buildable(
    out: &mut PlatOutcome,
    footprint: Footprint,
    frontage: Frontage,
    zone: Zone,
    walk_to_station: f64,
    siding_access: bool,
    ground: &dyn Ground,
) {
    match survey_lot(&footprint, ground) {
        Ok(slope) => out.lots.push(LotSpec {
            footprint,
            frontage,
            zone,
            slope,
            walk_to_station,
            siding_access,
        }),
        Err(Unbuildable::Water) => out.rejected_water += 1,
        Err(Unbuildable::TooSteep) => out.rejected_slope += 1,
    }
}

/// Rows of identical lots around a centre, for company towns and camps: up to
/// `count` lots, nearest rows first, skipping bad ground. Rows run along the frame's
/// `along` axis and face each other in pairs across a street.
pub fn plat_rows(
    frame: &SiteFrame,
    count: usize,
    frontage: f64,
    depth: f64,
    ground: &dyn Ground,
) -> PlatOutcome {
    const LOTS_PER_ROW: i32 = 20;
    const ROWS_PER_SIDE: i32 = 8;
    let mut out = PlatOutcome::default();
    // On each side of the centre, rows in pairs facing each other across a street and
    // backing onto the next pair: row n's centre is n lot depths plus the streets
    // passed so far out from the centre line. Sides alternate so the settlement grows
    // round its centre.
    'rows: for n in 0..ROWS_PER_SIDE {
        let offset = f64::from(n) * depth + f64::from((n + 1) / 2) * t::STREET_WIDTH + depth / 2.0;
        let facing = if n % 2 == 0 { 1.0 } else { -1.0 };
        for side in [1.0, -1.0] {
            let v = side * offset;
            for m in 0..LOTS_PER_ROW {
                if out.lots.len() >= count {
                    break 'rows;
                }
                let m = if m % 2 == 0 { m / 2 } else { -(m + 1) / 2 };
                let u = f64::from(m) * frontage;
                let footprint = Footprint {
                    centre: frame.to_world(u, v),
                    facing: frame.dir_to_world(0.0, side * facing),
                    frontage,
                    depth,
                };
                let walk = u.abs() + v.abs();
                push_if_buildable(&mut out, footprint, Frontage::SideStreet, Zone::Residential, walk, false, ground);
            }
        }
    }
    out
}

/// The station grounds: the railway's own land at the depot.
pub fn station_grounds(frame: &SiteFrame) -> Footprint {
    Footprint {
        centre: frame.origin,
        facing: frame.across.scale(-1.0),
        frontage: 2.0 * t::STATION_GROUNDS_HALF_LENGTH,
        depth: 2.0 * t::ROW_HALF_WIDTH,
    }
}

/// Whether a world point lies inside a footprint.
pub fn contains(fp: &Footprint, p: P2) -> bool {
    let d = p - fp.centre;
    let side = P2::new(-fp.facing.z, fp.facing.x);
    d.dot(fp.facing).abs() <= fp.depth / 2.0 && d.dot(side).abs() <= fp.frontage / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(_: f64, _: f64) -> f32 {
        10.0
    }

    #[test]
    fn every_plan_lays_out_lots_on_flat_ground() {
        for plan in [PlatPlan::TTown, PlatPlan::Orthogonal, PlatPlan::Symmetric] {
            let frame = SiteFrame::new(P2::new(0.0, 0.0), 0.0);
            let out = plat_ring(plan, &frame, 0, &flat);
            assert!(out.lots.len() > 40, "{plan:?} gave {}", out.lots.len());
            assert_eq!(out.rejected_water + out.rejected_slope, 0);
            assert!(out.lots.iter().any(|l| l.zone == Zone::Commercial));
            assert!(out.lots.iter().any(|l| l.siding_access));
        }
    }

    #[test]
    fn lots_do_not_overlap_each_other_or_the_station_grounds() {
        for plan in [PlatPlan::TTown, PlatPlan::Orthogonal, PlatPlan::Symmetric] {
            let frame = SiteFrame::new(P2::new(500.0, -200.0), 0.4);
            let mut lots = Vec::new();
            for ring in 0..3 {
                lots.extend(plat_ring(plan, &frame, ring, &flat).lots);
            }
            let grounds = station_grounds(&frame);
            for (n, a) in lots.iter().enumerate() {
                assert!(!contains(&grounds, a.footprint.centre), "{plan:?}");
                for b in &lots[n + 1..] {
                    assert!(!contains(&a.footprint, b.footprint.centre), "{plan:?} overlap");
                }
            }
        }
    }

    #[test]
    fn rings_do_not_repeat_blocks() {
        for plan in [PlatPlan::TTown, PlatPlan::Orthogonal, PlatPlan::Symmetric] {
            let mut seen = Vec::new();
            for ring in 0..5 {
                for b in blocks_in_ring(plan, ring) {
                    assert!(!seen.contains(&b), "{plan:?} repeats {b:?}");
                    seen.push(b);
                }
            }
        }
    }

    #[test]
    fn an_orthogonal_town_starts_on_one_side_of_the_track() {
        let frame = SiteFrame::new(P2::new(0.0, 0.0), 0.0);
        let first = plat_ring(PlatPlan::Orthogonal, &frame, 0, &flat);
        assert!(first
            .lots
            .iter()
            .filter(|l| !l.siding_access)
            .all(|l| frame.to_local(l.footprint.centre).1 > 0.0));
    }

    #[test]
    fn steep_and_wet_lots_are_rejected() {
        let wet = |x: f64, _: f64| if x > 0.0 { -1.0 } else { 5.0 };
        let fp = Footprint {
            centre: P2::new(1.0, 0.0),
            facing: P2::new(0.0, 1.0),
            frontage: 8.0,
            depth: 40.0,
        };
        assert_eq!(survey_lot(&fp, &wet), Err(Unbuildable::Water));
        let steep = |x: f64, _: f64| (100.0 + x * 0.5) as f32;
        assert_eq!(survey_lot(&fp, &steep), Err(Unbuildable::TooSteep));
        let gentle = |x: f64, _: f64| (100.0 + x * 0.05) as f32;
        let slope = survey_lot(&fp, &gentle).unwrap();
        assert!((slope - 0.05).abs() < 0.01);
    }

    #[test]
    fn company_rows_place_the_lots_asked_for() {
        let frame = SiteFrame::new(P2::new(0.0, 0.0), 1.0);
        let out = plat_rows(&frame, 30, t::COMPANY_LOT_FRONTAGE, t::COMPANY_LOT_DEPTH, &flat);
        assert_eq!(out.lots.len(), 30);
        for (n, a) in out.lots.iter().enumerate() {
            for b in &out.lots[n + 1..] {
                assert!(!contains(&a.footprint, b.footprint.centre));
            }
        }
    }
}
