//! The edges of lakes and seas, drawn between the cells by where the ground meets the
//! water.
use super::drainage::NONE;
use super::flow::Flow;
use super::LakeId;
use crate::field::Field;
use glam::DVec2;
use logistically_core::SEA_LEVEL;
use std::collections::BTreeMap;

/// The least a cell's height is taken to differ from the water level, metres, so that a
/// shore is never drawn through the middle of a cell.
const CLEAR: f32 = 0.5;

/// Standing water: a sea or a lake.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Standing {
    Sea(u32),
    Lake(LakeId),
}

#[derive(Clone, Debug)]
pub(super) struct Shores {
    /// Every sea, and then every lake in order of its id.
    pub bodies: Vec<(Standing, f32)>,
    /// Which of them covers each cell, or `NONE`.
    pub body_of: Vec<u32>,
    /// The shores of the sea, piece by piece, with which sea.
    pub coast: Vec<([DVec2; 2], u32)>,
    /// The rings of each lake, the outer shore first.
    pub rings: Vec<Vec<Vec<DVec2>>>,
}

/// The four cells round a point and the weight of each.
fn corners(heights: &Field<f32>, at: DVec2) -> [(usize, f32); 4] {
    let most = (heights.side() - 1) as f64;
    let place = |v: f64| {
        let f = ((v + heights.half()) / heights.cell() - 0.5).clamp(0.0, most);
        let low = f.floor().min((most - 1.0).max(0.0));
        (low as usize, (f - low) as f32)
    };
    let ((x, tx), (z, tz)) = (place(at.x), place(at.y));
    let (x1, z1) = ((x + 1).min(most as usize), (z + 1).min(most as usize));
    let side = heights.side();
    [
        (z * side + x, (1.0 - tx) * (1.0 - tz)),
        (z * side + x1, tx * (1.0 - tz)),
        (z1 * side + x, (1.0 - tx) * tz),
        (z1 * side + x1, tx * tz),
    ]
}

impl Shores {
    pub fn of(heights: &Field<f32>, flow: &Flow) -> Shores {
        let seas = flow.sea.iter().filter(|s| **s != NONE).max().map_or(0, |s| s + 1);
        let mut bodies: Vec<(Standing, f32)> = (0..seas).map(|s| (Standing::Sea(s), SEA_LEVEL)).collect();
        bodies.extend(flow.basins.iter().enumerate().map(|(i, b)| (Standing::Lake(LakeId(i as u32)), b.level)));
        let body_of = (0..heights.cells().len())
            .map(|i| match (flow.sea[i], flow.basin_of[i]) {
                (NONE, NONE) => NONE,
                (NONE, lake) => seas + lake,
                (sea, _) => sea,
            })
            .collect();
        let mut shores = Shores { bodies, body_of, coast: Vec::new(), rings: Vec::new() };
        shores.draw(heights, seas);
        shores
    }

    /// How far a cell is under a body's water, or if negative above it.
    fn under(&self, heights: &Field<f32>, cell: usize, body: u32) -> f32 {
        let depth = self.bodies[body as usize].1 - heights.cells()[cell];
        if self.body_of[cell] == body { depth.max(CLEAR) } else { depth.min(-CLEAR) }
    }

    /// The standing water over a point, and how deep at the survey's grain.
    pub fn body_at(&self, heights: &Field<f32>, at: DVec2) -> Option<(u32, f32)> {
        heights.cell_at(at)?;
        let corners = corners(heights, at);
        let mut last = NONE;
        for (cell, _) in corners {
            let body = self.body_of[cell];
            if body == NONE || body == last {
                continue;
            }
            last = body;
            let depth: f32 = corners.iter().map(|(c, w)| w * self.under(heights, *c, body)).sum();
            if depth > 0.0 {
                return Some((body, depth));
            }
        }
        None
    }

    /// Walks every square between four cell middles and draws the water's edge across it.
    /// Beyond the outermost middles the ground is taken to run on level to the map's edge.
    fn draw(&mut self, heights: &Field<f32>, seas: u32) {
        let side = heights.side();
        let wide = side + 2;
        let place = |i: usize| match i {
            0 => -heights.half(),
            i if i == side + 1 => heights.half(),
            i => -heights.half() + (i as f64 - 0.5) * heights.cell(),
        };
        let cell = |x: usize, z: usize| (z.clamp(1, side) - 1) * side + (x.clamp(1, side) - 1);
        // For each lake, where each piece of shore starts, where it leads, and the point.
        let mut pieces: Vec<BTreeMap<usize, (usize, DVec2)>> = vec![BTreeMap::new(); self.bodies.len() - seas as usize];
        for z in 0..side + 1 {
            for x in 0..side + 1 {
                // Clockwise as seen from above, from the north-west.
                let round = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)];
                let cells = round.map(|(x, z)| cell(x, z));
                let here = cells.map(|c| self.body_of[c]);
                if here.iter().all(|b| *b == here[0]) {
                    continue;
                }
                for (k, body) in here.iter().copied().enumerate() {
                    if body == NONE || here[..k].contains(&body) {
                        continue;
                    }
                    let depth = cells.map(|c| self.under(heights, c, body));
                    // Where the edge crosses each side of the square, going round: into the
                    // water or out of it.
                    let (mut ins, mut outs) = (Vec::new(), Vec::new());
                    for a in 0..4 {
                        let b = (a + 1) % 4;
                        if (depth[a] > 0.0) == (depth[b] > 0.0) {
                            continue;
                        }
                        let t = (depth[a] / (depth[a] - depth[b])) as f64;
                        let ((ax, az), (bx, bz)) = (round[a], round[b]);
                        let at = DVec2::new(place(ax), place(az)).lerp(DVec2::new(place(bx), place(bz)), t);
                        // A number for this side that the square across it gives as well.
                        let key = (az.min(bz) * wide + ax.min(bx)) * 2 + usize::from(ax == bx);
                        if depth[b] > 0.0 { ins.push((key, at)) } else { outs.push((key, at)) }
                    }
                    // With water at two opposite corners, the middle says whether it joins.
                    if ins.len() == 2 && depth.iter().sum::<f32>() > 0.0 {
                        outs.rotate_left(1);
                    }
                    if ins.len() == 2 && depth[0] > 0.0 {
                        // Going round from a wet corner the first crossing is a way out, so
                        // each way in is followed by the next way out along.
                        outs.rotate_left(1);
                    }
                    for (from, to) in ins.into_iter().zip(outs) {
                        if body < seas {
                            self.coast.push(([from.1, to.1], body));
                        } else {
                            pieces[(body - seas) as usize].insert(from.0, (to.0, from.1));
                        }
                    }
                }
            }
        }
        self.rings = pieces.into_iter().map(rings).collect();
    }
}

/// Joins pieces end to end into closed rings, the one round the most ground first.
fn rings(mut pieces: BTreeMap<usize, (usize, DVec2)>) -> Vec<Vec<DVec2>> {
    let mut rings: Vec<(f64, Vec<DVec2>)> = Vec::new();
    while let Some((_, (mut next, at))) = pieces.pop_first() {
        let mut ring = vec![at];
        while let Some((after, at)) = pieces.remove(&next) {
            ring.push(at);
            next = after;
        }
        if ring.len() >= 3 {
            rings.push((area(&ring).abs(), ring));
        }
    }
    rings.sort_by(|a, b| b.0.total_cmp(&a.0));
    rings.into_iter().map(|(_, ring)| ring).collect()
}

pub(super) fn area(ring: &[DVec2]) -> f64 {
    (0..ring.len()).map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()])).sum::<f64>() / 2.0
}
