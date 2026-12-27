//! The cells that carry rivers, joined into courses.
use super::drainage::{NONE, on_edge, round};
use super::flow::{Flow, mean};
use super::shores::{Shores, Standing};
use super::{CoursePoint, Lake, LakeId, LakeKind, Mouth, Rise, RiverId, Rules, Watercourse};
use crate::field::Field;
use crate::waters::ByMonth;
use glam::DVec2;
use logistically_core::{Ground, SEA_LEVEL};

/// Places along each side of a cell at which the ground is looked at to find where in the
/// cell the river lies.
const LOOKS: usize = 3;

/// A river as the cells it runs through.
struct Stem {
    /// Source first.
    cells: Vec<u32>,
    /// The stem it joins, if it joins one.
    joins: Option<usize>,
}

pub(super) fn trace(
    ground: &dyn Ground,
    heights: &Field<f32>,
    flow: &Flow,
    shores: &Shores,
    rules: &Rules,
) -> (Vec<Watercourse>, Vec<Lake>) {
    let (stems, stem_of) = stems(heights, flow, rules);
    let levels = Levels::of(ground, heights, flow, rules);

    // Parents are drawn before what joins them, so that a tributary can end on the line.
    let mut rivers: Vec<Option<Watercourse>> = stems.iter().map(|_| None).collect();
    // Where each cell's own point came to be on its river's line.
    let mut along_of: Vec<Vec<f64>> = vec![Vec::new(); stems.len()];
    let mut drawing: Vec<usize> = (0..stems.len()).filter(|s| stems[*s].joins.is_none()).collect();
    let mut joiners: Vec<Vec<usize>> = vec![Vec::new(); stems.len()];
    for (s, stem) in stems.iter().enumerate() {
        if let Some(parent) = stem.joins {
            joiners[parent].push(s);
        }
    }
    let mut done = 0;
    while done < drawing.len() {
        let s = drawing[done];
        done += 1;
        drawing.extend(&joiners[s]);
        let stem = &stems[s];
        let last = stem.cells[stem.cells.len() - 1];
        let to = flow.down[last as usize];
        let mut joint = None;
        if let Some(parent) = stem.joins
            && let Some(river) = &rivers[parent]
        {
            let along = along_of[parent].get(stem_of[to as usize].1 as usize).copied().unwrap_or(river.length());
            joint = Some((RiverId(parent as u32), river.at(along)));
        }
        let (river, along) = draw(s, stem, joint, to, heights, flow, shores, &levels, rules);
        rivers[s] = Some(river);
        along_of[s] = along;
    }
    let mut rivers: Vec<Watercourse> = rivers.into_iter().flatten().collect();
    let joins: Vec<(RiverId, RiverId, f64)> = rivers
        .iter()
        .filter_map(|r| if let Mouth::River { id, along } = r.mouth { Some((id, r.id, along)) } else { None })
        .collect();
    for (parent, id, along) in joins {
        if let Some(parent) = rivers.get_mut(parent.0 as usize) {
            parent.joined_by.push((id, along));
        }
    }
    for river in &mut rivers {
        river.joined_by.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    }
    let lakes = lakes(heights, flow, shores, &rivers);
    (rivers, lakes)
}

/// Splits the river cells into stems: at each meeting the greater river keeps its name.
/// Greatest at the mouth first. Also gives each cell its stem and place in it.
fn stems(heights: &Field<f32>, flow: &Flow, rules: &Rules) -> (Vec<Stem>, Vec<(u32, u32)>) {
    let count = flow.down.len();
    let size = |i: u32| mean(&flow.flow[i as usize]);
    let mut main = vec![NONE; count];
    for &i in flow.order.iter().filter(|i| flow.river[**i as usize]) {
        let to = flow.down[i as usize];
        if to != NONE && flow.river[to as usize] {
            let best = &mut main[to as usize];
            if *best == NONE || (size(i), std::cmp::Reverse(i)) > (size(*best), std::cmp::Reverse(*best)) {
                *best = i;
            }
        }
    }
    // Stems from their mouths up, which visits each stem before what joins it.
    let mut out: Vec<Stem> = Vec::new();
    let mut stem_of = vec![(NONE, 0u32); count];
    for &i in flow.order.iter().rev().filter(|i| flow.river[**i as usize]) {
        let to = flow.down[i as usize];
        let runs_on = to != NONE && flow.river[to as usize];
        if runs_on && main[to as usize] == i {
            continue;
        }
        let mut cells = vec![i];
        let mut at = i;
        while main[at as usize] != NONE {
            at = main[at as usize];
            cells.push(at);
        }
        cells.reverse();
        for (k, c) in cells.iter().enumerate() {
            stem_of[*c as usize] = (out.len() as u32, k as u32);
        }
        // Marked with the cell it meets for now; the stem that cell is on may come later.
        out.push(Stem { cells, joins: runs_on.then_some(to as usize) });
    }
    for stem in &mut out {
        stem.joins = stem.joins.map(|to| stem_of[to].0 as usize);
    }

    // Short stubs that nothing joins are left out, unless they drain a lake or run from
    // one body of water to another.
    let mut joined = vec![false; out.len()];
    out.iter().filter_map(|s| s.joins).for_each(|p| joined[p] = true);
    let from_lake = |cell: u32| flow.basins.iter().any(|b| b.exit == cell);
    let keep: Vec<bool> = out
        .iter()
        .enumerate()
        .map(|(s, stem)| joined[s] || stem.cells.len() as f64 * heights.cell() >= rules.shortest || from_lake(stem.cells[0]))
        .collect();
    let mut ranked: Vec<usize> = (0..out.len()).filter(|s| keep[*s]).collect();
    ranked.sort_by(|a, b| {
        let mouth = |s: usize| out[s].cells[out[s].cells.len() - 1];
        size(mouth(*b)).total_cmp(&size(mouth(*a))).then(mouth(*a).cmp(&mouth(*b)))
    });
    let mut place = vec![usize::MAX; out.len()];
    ranked.iter().enumerate().for_each(|(new, old)| place[*old] = new);
    for cell in &mut stem_of {
        if cell.0 != NONE {
            let new = place[cell.0 as usize];
            *cell = if new == usize::MAX { (NONE, 0) } else { (new as u32, cell.1) };
        }
    }
    let mut taken: Vec<Option<Stem>> = out.into_iter().map(Some).collect();
    let stems = ranked
        .iter()
        .filter_map(|old| taken[*old].take())
        .map(|s| Stem { joins: s.joins.map(|p| place[p]), ..s })
        .collect();
    (stems, stem_of)
}

/// Where in each river cell the river lies, and how high its banks and bed are.
struct Levels {
    at: Vec<DVec2>,
    bank: Vec<f32>,
    bed: Vec<f32>,
    /// Times as wide as usual the river is, from the shape of the valley.
    spread: Vec<f32>,
}

impl Levels {
    fn of(ground: &dyn Ground, heights: &Field<f32>, flow: &Flow, rules: &Rules) -> Levels {
        let count = flow.down.len();
        let side = heights.side();
        let mut out = Levels { at: vec![DVec2::ZERO; count], bank: vec![f32::INFINITY; count], bed: vec![f32::INFINITY; count], spread: vec![1.0; count] };
        for basin in &flow.basins {
            if basin.exit != NONE {
                out.bank[basin.exit as usize] = basin.level;
            }
        }
        // Down from the sources: never above the ground, nor above anything upstream.
        for &i in flow.order.iter().filter(|i| flow.river[**i as usize]) {
            let here = i as usize;
            let middle = heights.centre(here % side, here / side);
            let (mut lowest, mut at) = (heights.cells()[here], middle);
            for a in 0..LOOKS {
                for b in 0..LOOKS {
                    let off = |k: usize| (k as f64 / (LOOKS - 1) as f64 - 0.5) * 0.7 * heights.cell();
                    let place = middle + DVec2::new(off(a), off(b));
                    let height = ground.height(place.x, place.y);
                    if height < lowest {
                        (lowest, at) = (height, place);
                    }
                }
            }
            out.at[here] = at;
            out.bank[here] = out.bank[here].min(lowest);
            let to = flow.down[here];
            if to != NONE && flow.river[to as usize] {
                out.bank[to as usize] = out.bank[to as usize].min(out.bank[here]);
            }
        }
        // Up from the mouths: never below the lake or sea it runs into.
        for &i in flow.order.iter().rev().filter(|i| flow.river[**i as usize]) {
            let to = flow.down[i as usize] as usize;
            let base = if to == NONE as usize {
                f32::NEG_INFINITY
            } else if flow.river[to] {
                out.bank[to]
            } else if flow.sea[to] != NONE {
                SEA_LEVEL
            } else if flow.basin_of[to] != NONE {
                flow.basins[flow.basin_of[to] as usize].level
            } else {
                f32::NEG_INFINITY
            };
            out.bank[i as usize] = out.bank[i as usize].max(base);
        }
        for &i in flow.order.iter().filter(|i| flow.river[**i as usize]) {
            let here = i as usize;
            out.spread[here] = spread(heights, i, flow.down[here], out.bank[here], rules);
            let (_, depth) = rules.channel(bank_full(&flow.flow[here], rules), out.spread[here]);
            out.bed[here] = out.bed[here].min(out.bank[here] - depth);
            let to = flow.down[here];
            if to != NONE {
                out.bed[to as usize] = out.bed[to as usize].min(out.bed[here]);
            }
        }
        out
    }
}

/// How much wider or narrower than usual a river is in a cell, by how steeply the ground
/// goes up on the flatter side of it. A valley narrower than the survey's cells is not
/// seen.
fn spread(heights: &Field<f32>, cell: u32, to: u32, bank: f32, rules: &Rules) -> f32 {
    let side = heights.side() as i32;
    let (x, z) = (cell as i32 % side, cell as i32 / side);
    if to == NONE {
        return 1.0;
    }
    let (dx, dz) = (to as i32 % side - x, to as i32 / side - z);
    // A lake's outlet may lead further than the next cell; such a cell carries no river.
    let (dx, dz) = (dx.clamp(-1, 1), dz.clamp(-1, 1));
    let run = heights.cell() as f32 * ((dx * dx + dz * dz) as f32).sqrt().max(1.0);
    // Two cells out as well as one, since the bottom of a valley may be two cells wide.
    let rise = |way: i32| {
        [1, 2].map(|far| {
            let (x, z) = (x - dz * way * far, z + dx * way * far);
            let on = x >= 0 && z >= 0 && x < side && z < side;
            if on { (heights.get(x as usize, z as usize) - bank) / (run * far as f32) } else { 0.0 }
        })
    };
    let steep = |way: i32| rise(way).into_iter().fold(0.0, f32::max);
    let shut = (steep(1).min(steep(-1)) / rules.shut_in).clamp(0.0, 1.0);
    rules.open_width + (rules.shut_in_width - rules.open_width) * shut
}

fn bank_full(flow: &[f32; 12], rules: &Rules) -> f32 {
    flow.iter().copied().fold(0.0, f32::max) * rules.bank_full
}

/// Draws one river. Also gives how far down the finished line each of its cells came.
fn draw(
    s: usize,
    stem: &Stem,
    joint: Option<(RiverId, CoursePoint)>,
    to: u32,
    heights: &Field<f32>,
    flow: &Flow,
    shores: &Shores,
    levels: &Levels,
    rules: &Rules,
) -> (Watercourse, Vec<f64>) {
    let side = heights.side();
    let centre = |i: u32| heights.centre(i as usize % side, i as usize / side);
    let first = stem.cells[0];
    let last = stem.cells[stem.cells.len() - 1];

    // The line starts from the lake it drains, if it does, and runs on past its last cell
    // to whatever it runs into.
    let source = flow.basins.iter().position(|b| b.exit == first);
    let mut line: Vec<DVec2> = Vec::with_capacity(stem.cells.len() + 2);
    if let Some(lake) = source {
        // The nearest of the lake's own cells to the outlet.
        let from = round(side, first).map(|(n, _)| n).find(|n| flow.basin_of[*n as usize] == lake as u32);
        line.push(centre(from.unwrap_or(first)));
    }
    let lead = line.len();
    line.extend(stem.cells.iter().map(|c| levels.at[*c as usize]));
    let water = if to == NONE { None } else { Some(shores.body_of[to as usize]).filter(|b| *b != NONE) };
    let mouth = match (&joint, water) {
        (Some((id, point)), _) => {
            line.push(point.at);
            Mouth::River { id: *id, along: point.along }
        }
        (None, Some(body)) => {
            line.push(centre(to));
            match shores.bodies[body as usize].0 {
                Standing::Sea(_) => Mouth::Sea,
                Standing::Lake(id) => Mouth::Lake(id),
            }
        }
        (None, None) if to == NONE && on_edge(side, last) => {
            // Straight off the nearest edge.
            let at = levels.at[last as usize];
            let half = heights.half();
            let off = [DVec2::new(-half, at.y), DVec2::new(half, at.y), DVec2::new(at.x, -half), DVec2::new(at.x, half)];
            line.extend(off.into_iter().min_by(|a, b| a.distance(at).total_cmp(&b.distance(at))));
            Mouth::MapEdge
        }
        (None, None) => {
            if to != NONE {
                line.push(centre(to));
            }
            Mouth::Lost
        }
    };
    if line.len() == 1 {
        line.insert(0, centre(first) + DVec2::splat(heights.cell() * 0.4));
    }

    for _ in 0..rules.smoothing {
        let before = line.clone();
        for k in 1..line.len() - 1 {
            line[k] = before[k] * 0.5 + (before[k - 1] + before[k + 1]) * 0.25;
        }
    }

    // A curve through the points, so that no corner shows.
    let parts = rules.points_per_cell.max(1);
    let mut curve: Vec<(DVec2, f64)> = Vec::with_capacity(line.len() * parts);
    for k in 0..line.len() - 1 {
        let (a, b, c, d) = (line[k.saturating_sub(1)], line[k], line[k + 1], line[(k + 2).min(line.len() - 1)]);
        for part in 0..parts {
            let t = part as f64 / parts as f64;
            let at = 0.5
                * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            curve.push((at, k as f64 + t));
        }
    }
    curve.push((line[line.len() - 1], (line.len() - 1) as f64));

    // Cut back to the shores at either end.
    let covered = |at: DVec2, body: u32| shores.body_at(heights, at).is_some_and(|(b, _)| b == body);
    let shore = |mut wet: (DVec2, f64), mut dry: (DVec2, f64), body: u32| {
        for _ in 0..12 {
            let middle = ((wet.0 + dry.0) * 0.5, (wet.1 + dry.1) * 0.5);
            if covered(middle.0, body) { wet = middle } else { dry = middle }
        }
        dry
    };
    if let Some(body) = water.filter(|_| joint.is_none())
        && let Some(k) = curve.iter().rposition(|p| !covered(p.0, body))
        && k + 1 < curve.len()
    {
        let end = shore(curve[k + 1], curve[k], body);
        curve.truncate(k + 1);
        curve.push(end);
    }
    if let Some(lake) = source {
        let body = shores.bodies.iter().position(|b| b.0 == Standing::Lake(LakeId(lake as u32))).map_or(NONE, |b| b as u32);
        if let Some(k) = curve.iter().position(|p| !covered(p.0, body))
            && k > 0
        {
            let start = shore(curve[k - 1], curve[k], body);
            curve.drain(..k);
            curve.insert(0, start);
        }
    }
    curve.dedup_by(|b, a| a.0.distance(b.0) < 1.0);
    if curve.len() == 1 {
        curve.push((curve[0].0 + DVec2::new(1.0, 0.0), curve[0].1 + 1e-3));
    }

    let own = |place: f64| ((place - lead as f64).floor().max(0.0) as usize).min(stem.cells.len() - 1);
    let mut along = 0.0;
    let mut points: Vec<CoursePoint> = Vec::with_capacity(curve.len());
    let (mut bed_before, mut bank_before) = (f32::INFINITY, f32::INFINITY);
    for (n, (at, place)) in curve.iter().enumerate() {
        if n > 0 {
            along += at.distance(curve[n - 1].0);
        }
        let (a, b) = (stem.cells[own(*place)], stem.cells[own(place + 1.0)]);
        let t = (place - lead as f64).clamp(0.0, (stem.cells.len() - 1) as f64).fract() as f32;
        let mix = |v: &[f32]| v[a as usize] + (v[b as usize] - v[a as usize]) * t;
        let q = flow.flow[a as usize];
        let full = bank_full(&q, rules);
        let (width, depth) = rules.channel(full, levels.spread[a as usize]);
        let (mut bed, mut bank) = (mix(&levels.bed), mix(&levels.bank));
        if n + 1 == curve.len()
            && let Some((_, point)) = &joint
        {
            bed = point.bed;
            bank = point.bank;
        }
        bed = bed.min(bed_before);
        bank = bank.min(bank_before);
        (bed_before, bank_before) = (bed, bank);
        points.push(CoursePoint { at: *at, along, bed, bank, width, depth, bank_full: full, flow: ByMonth(q) });
    }
    let alongs = (0..stem.cells.len())
        .map(|k| {
            let n = curve.partition_point(|p| p.1 < (k + lead) as f64).min(points.len() - 1);
            points[n].along
        })
        .collect();
    let river = Watercourse {
        id: RiverId(s as u32),
        rise: source.map_or(Rise::Springs, |l| Rise::Lake(LakeId(l as u32))),
        mouth,
        dry: points.iter().filter(|p| p.flow.least() <= 0.0).count() * 2 >= points.len(),
        points,
        joined_by: Vec::new(),
    };
    (river, alongs)
}

fn lakes(heights: &Field<f32>, flow: &Flow, shores: &Shores, rivers: &[Watercourse]) -> Vec<Lake> {
    let side = heights.side();
    let mut lakes: Vec<Lake> = flow
        .basins
        .iter()
        .enumerate()
        .map(|(i, b)| Lake {
            id: LakeId(i as u32),
            kind: b.kind,
            at: heights.centre(b.cells[0] as usize % side, b.cells[0] as usize / side),
            level: b.level,
            floor: b.floor,
            depth: b.depth,
            area: b.cells.len() as f64 * heights.cell().powi(2),
            volume: b.volume,
            outflow: if b.kind == LakeKind::Fresh { b.outflow } else { ByMonth::ZERO },
            shore: shores.rings.get(i).cloned().unwrap_or_default(),
            fed_by: Vec::new(),
            outlet: None,
        })
        .collect();
    for river in rivers {
        if let Mouth::Lake(id) = river.mouth {
            lakes[id.0 as usize].fed_by.push(river.id);
        }
        if let Rise::Lake(id) = river.rise {
            lakes[id.0 as usize].outlet = Some(river.id);
        }
    }
    lakes
}
