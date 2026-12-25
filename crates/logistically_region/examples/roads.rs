//! Lays roads over a country made up for the purpose, with rivers of its own, and draws a
//! picture of it: `cargo run -p logistically_region --example roads --release -- [seed]
//! [places] [file.png] [half-width in metres] [real]`. With `real` the water is the game's
//! own hydrology under a plain made-up climate. Seed 0 is a level plain with no water.
//! With `HELD=1` in the environment the east of the map is surveyed and taken up: squares
//! in the north, long lots in the south and a closed reserve among the squares.
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Rng, Sky, TownId};
use logistically_region::waters::{ByMonth, Crossing, Dry, Source, WaterKind, Waters};
use logistically_region::{CrossingKind, Lines, Place, RoadClass, RoadRules, Roads, Survey, Tenure, Unsurveyed};
use std::collections::BinaryHeap;
use std::time::Instant;

mod png;

/// Metres between the points the rivers are found over.
const GRAIN: f64 = 2048.0;
const PIXELS: usize = 1600;

/// Wet winters, cold enough for snow on high ground.
struct Weather;

impl Sky for Weather {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, _x: f64, _z: f64, elevation: f64) -> Normals {
        Normals {
            temperature: std::array::from_fn(|m| {
                9.0 - 12.0 * ((m as f64 - 0.5) / 12.0 * std::f64::consts::TAU).cos() - 0.0065 * elevation
            }),
            precipitation: [60.0, 55.0, 65.0, 75.0, 90.0, 90.0, 70.0, 60.0, 60.0, 60.0, 65.0, 65.0],
        }
    }
}

struct Hills(u64);

impl Hills {
    fn knot(&self, x: i64, z: i64, octave: u64) -> f64 {
        Rng::new(self.0 ^ (x as u64).wrapping_mul(0x9E37_79B9) ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4) ^ (octave << 57)).unit()
    }

    fn noise(&self, x: f64, z: f64, octave: u64) -> f64 {
        let (ix, iz) = (x.floor(), z.floor());
        let ease = |t: f64| t * t * (3.0 - 2.0 * t);
        let (tx, tz) = (ease(x - ix), ease(z - iz));
        let (ix, iz) = (ix as i64, iz as i64);
        let row = |z: i64| self.knot(ix, z, octave) * (1.0 - tx) + self.knot(ix + 1, z, octave) * tx;
        row(iz) * (1.0 - tz) + row(iz + 1) * tz
    }
}

impl Ground for Hills {
    fn height(&self, x: f64, z: f64) -> f32 {
        if self.0 == 0 {
            return 50.0;
        }
        let broad = self.noise(x / 330_000.0, z / 330_000.0, 0) * 0.65 + self.noise(x / 150_000.0, z / 150_000.0, 1) * 0.35;
        let range = ((broad - 0.5) / 0.22).clamp(0.0, 1.0);
        let (mut ridges, mut size, mut width) = (0.0, 1.0, 60_000.0);
        for octave in 2..8 {
            let n = 1.0 - (2.0 * self.noise(x / width, z / width, octave) - 1.0).abs();
            ridges += n * n * size;
            (size, width) = (size * 0.48, width * 0.5);
        }
        let hills = self.noise(x / 14_000.0, z / 14_000.0, 9) * 60.0 + self.noise(x / 3500.0, z / 3500.0, 10) * 18.0;
        ((broad - 0.27) * 1500.0 + hills + range * ridges * 1000.0) as f32
    }
}

/// Water found by filling the hollows and following the fall of the land.
struct Rivers {
    half: f64,
    side: usize,
    lake: Vec<bool>,
    /// The bed out of each point: its two ends, the flow over the year and its fall.
    beds: Vec<Option<(DVec2, DVec2, f64, f64)>>,
}

impl Rivers {
    fn find(ground: &Hills, half: f64) -> Rivers {
        let side = (2.0 * half / GRAIN) as usize;
        let mut rng = Rng::new(ground.0 ^ 77);
        let at: Vec<DVec2> = (0..side * side)
            .map(|i| {
                let jog = DVec2::new(rng.range(0.15, 0.85), rng.range(0.15, 0.85));
                (DVec2::new((i % side) as f64, (i / side) as f64) + jog) * GRAIN - half
            })
            .collect();
        let height: Vec<f64> = at.iter().map(|p| ground.height(p.x, p.y) as f64).collect();
        let mut full = vec![f64::INFINITY; side * side];
        let mut down = vec![usize::MAX; side * side];
        let mut heap = BinaryHeap::new();
        let key = |h: f64| std::cmp::Reverse((h * 1000.0) as i64);
        for i in 0..side * side {
            let edge = i % side == 0 || i % side == side - 1 || i / side == 0 || i / side == side - 1;
            if edge || height[i] < 0.0 {
                full[i] = height[i].max(0.0);
                heap.push((key(full[i]), i));
            }
        }
        let mut order = Vec::new();
        while let Some((_, i)) = heap.pop() {
            order.push(i);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                let (x, z) = ((i % side) as i64 + dx, (i / side) as i64 + dz);
                if x < 0 || z < 0 || x >= side as i64 || z >= side as i64 {
                    continue;
                }
                let j = z as usize * side + x as usize;
                if full[j] == f64::INFINITY {
                    full[j] = height[j].max(full[i] + 0.01);
                    down[j] = i;
                    heap.push((key(full[j]), j));
                }
            }
        }
        // Hollows deep enough to hold a lake; the shallower are taken to have silted up.
        let lake: Vec<bool> = (0..side * side).map(|i| height[i] < 0.0 || full[i] - height[i] > 25.0).collect();
        let mut flow = vec![GRAIN * GRAIN * 1e-8; side * side]; // about 300 mm of rain a year run off
        for &i in order.iter().rev() {
            if down[i] != usize::MAX {
                flow[down[i]] += flow[i];
            }
        }
        let beds = (0..side * side)
            .map(|i| {
                let j = down[i];
                (j != usize::MAX && flow[i] > 4.0 && !lake[i])
                    .then(|| (at[i], at[j], flow[i], ((full[i] - full[j]) / at[i].distance(at[j])).max(0.0)))
            })
            .collect();
        Rivers { half, side, lake, beds }
    }

    fn cell(&self, at: DVec2) -> (i64, i64) {
        (((at.x + self.half) / GRAIN).floor() as i64, ((at.y + self.half) / GRAIN).floor() as i64)
    }

    fn index(&self, x: i64, z: i64) -> Option<usize> {
        let on = |v: i64| v >= 0 && v < self.side as i64;
        (on(x) && on(z)).then(|| z as usize * self.side + x as usize)
    }

    fn is_lake(&self, at: DVec2) -> bool {
        let (x, z) = self.cell(at);
        self.index(x, z).is_some_and(|i| self.lake[i])
    }
}

impl Waters for Rivers {
    fn sources(&self, _at: DVec2, _reach: f64) -> Vec<Source> {
        Vec::new()
    }

    fn crossings(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        // A long line is looked at a piece at a time.
        let pieces = (from.distance(to) / GRAIN).ceil().max(1.0) as usize;
        let mut all = Vec::new();
        for n in 0..pieces {
            let at = |n: usize| if n == pieces { to } else { from.lerp(to, n as f64 / pieces as f64) };
            let before = from.distance(at(n));
            all.extend(self.piece(at(n), at(n + 1)).into_iter().map(|c| Crossing { along: c.along + before, ..c }));
        }
        all
    }

    fn is_water(&self, at: DVec2) -> bool {
        self.is_lake(at)
    }
}

impl Rivers {
    fn piece(&self, from: DVec2, to: DVec2) -> Vec<Crossing> {
        let mut out = Vec::new();
        let way = to - from;
        let mid = (from + to) / 2.0;
        if (0..=8).any(|n| self.is_lake(from.lerp(to, n as f64 / 8.0))) {
            let deep = ByMonth::steady(20.0);
            let along = way.length() / 2.0;
            out.push(Crossing { kind: WaterKind::Lake, at: mid, along, width: ByMonth::steady(2000.0), depth: deep, flow: ByMonth::ZERO });
        }
        let ((ax, az), (bx, bz)) = (self.cell(from), self.cell(to));
        for z in az.min(bz) - 1..=az.max(bz) + 1 {
            for x in ax.min(bx) - 1..=ax.max(bx) + 1 {
                let Some((a, b, flow, fall)) = self.index(x, z).and_then(|i| self.beds[i]) else { continue };
                let bed = b - a;
                let turn = way.perp_dot(bed);
                let (t, u) = ((a - from).perp_dot(bed) / turn, (a - from).perp_dot(way) / turn);
                if turn == 0.0 || !(0.0..1.0).contains(&t) || !(0.0..1.0).contains(&u) {
                    continue;
                }
                // Snow melt in spring and little by the end of summer.
                const YEAR: [f64; 12] = [0.6, 0.6, 1.0, 2.0, 2.8, 2.0, 0.9, 0.4, 0.3, 0.4, 0.5, 0.5];
                let mut c = Crossing {
                    kind: WaterKind::River,
                    at: from + way * t,
                    along: way.length() * t,
                    width: ByMonth::ZERO,
                    depth: ByMonth::ZERO,
                    flow: ByMonth::ZERO,
                };
                for m in 0..12 {
                    let q = flow * YEAR[m];
                    let speed = (0.8 + 6.0 * fall.sqrt()) * q.powf(0.1);
                    let width = 6.0 * q.sqrt();
                    c.flow.0[m] = q as f32;
                    c.width.0[m] = width as f32;
                    c.depth.0[m] = (q / (width * speed * 2.0 / 3.0)) as f32;
                }
                out.push(c);
            }
        }
        out.sort_by(|a, b| a.along.total_cmp(&b.along));
        out
    }
}

/// Wild in the west and held in the east, with a frontier between.
struct East(f64);

impl East {
    fn reserve(&self) -> (DVec2, f64) {
        (DVec2::new(0.62, -0.45) * self.0, 0.11 * self.0)
    }
}

impl Tenure for East {
    fn survey(&self, at: DVec2) -> Survey {
        if at.x < 0.0 {
            Survey::Open
        } else if at.y < 0.1 * self.0 {
            Survey::Sections(Lines { origin: DVec2::ZERO, bearing: 0.24, between: 1609.0, between_cross: 1609.0 })
        } else {
            Survey::LongLots(Lines { origin: DVec2::ZERO, bearing: -0.6, between: 1750.0, between_cross: 5000.0 })
        }
    }

    fn taken(&self, at: DVec2) -> f32 {
        (at.x / (0.2 * self.0)).clamp(0.0, 1.0) as f32
    }

    fn bars(&self, from: DVec2, to: DVec2) -> bool {
        let (centre, radius) = self.reserve();
        let way = to - from;
        let t = ((centre - from).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
        (from + way * t).distance(centre) < radius
    }
}

struct Picture {
    half: f64,
    pixels: Vec<[u8; 3]>,
}

impl Picture {
    fn spot(&mut self, at: DVec2, radius: f64, colour: [u8; 3]) {
        let scale = PIXELS as f64 / (2.0 * self.half);
        let (x, z) = ((at.x + self.half) * scale, (at.y + self.half) * scale);
        let r = radius.ceil() as i64;
        for dz in -r..=r {
            for dx in -r..=r {
                let (px, pz) = (x as i64 + dx, z as i64 + dz);
                let off = DVec2::new(px as f64 + 0.5 - x, pz as f64 + 0.5 - z).length();
                if off <= radius && px >= 0 && pz >= 0 && px < PIXELS as i64 && pz < PIXELS as i64 {
                    self.pixels[pz as usize * PIXELS + px as usize] = colour;
                }
            }
        }
    }

    fn line(&mut self, a: DVec2, b: DVec2, radius: f64, colour: [u8; 3]) {
        let steps = (a.distance(b) * PIXELS as f64 / (2.0 * self.half) * 2.0).ceil().max(1.0);
        for i in 0..=steps as usize {
            self.spot(a.lerp(b, i as f64 / steps), radius, colour);
        }
    }
}

fn dry(ground: &dyn Ground, waters: &dyn Waters, at: DVec2) -> bool {
    ground.height(at.x, at.y) > 0.0 && !waters.is_water(at)
}

/// Square kilometres that can be walked to from a place, up to 20,000.
fn flood(from: DVec2, open: impl Fn(DVec2, DVec2) -> bool) -> usize {
    let point = |(x, z): (i32, i32)| from + DVec2::new(x as f64, z as f64) * 1000.0;
    let mut seen = std::collections::BTreeSet::from([(0, 0)]);
    let mut next = vec![(0, 0)];
    while let Some((x, z)) = next.pop() {
        for to in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
            if seen.len() < 20_000 && !seen.contains(&to) && open(point((x, z)), point(to)) {
                seen.insert(to);
                next.push(to);
            }
        }
    }
    seen.len()
}

fn island(at: DVec2, dry: &dyn Fn(DVec2) -> bool) -> usize {
    flood(at, |_, to| dry(to))
}

fn place_alone(at: DVec2, ground: &dyn Ground, waters: &dyn Waters) -> usize {
    flood(at, |from, to| dry(ground, waters, to) && waters.crossings(from, to).is_empty())
}

fn main() {
    let mut words = std::env::args().skip(1);
    let seed: u64 = words.next().map_or(3, |w| w.parse().expect("a seed"));
    let count: usize = words.next().map_or(400, |w| w.parse().expect("a number of places"));
    let file = words.next().unwrap_or_else(|| "roads.png".to_string());
    let half: f64 = words.next().map_or(524_288.0, |w| w.parse().expect("metres"));
    let ground = Hills(seed);
    let start = Instant::now();
    let own = Rivers::find(&ground, half);
    let real = words.next().map(|_| logistically_region::Hydrology::survey(&ground, &Weather, half, &Default::default()));
    let rivers: &(dyn Waters + Sync) = if seed == 0 {
        &Dry
    } else if let Some(real) = &real { real } else { &own };
    println!("rivers found in {:.1} s", start.elapsed().as_secs_f64());

    let east = East(half);
    let held = std::env::var_os("HELD").is_some();
    let tenure: &(dyn Tenure + Sync) = if held { &east } else { &Unsurveyed };

    let mut rng = Rng::new(seed ^ 12);
    let mut places: Vec<Place> = Vec::new();
    while places.len() < count {
        let at = DVec2::new(rng.range(-half, half), rng.range(-half, half)) * 0.99;
        let height = ground.height(at.x, at.y) as f64;
        let apart = places.iter().all(|p| p.at.distance(at) > 6000.0);
        if height > 1.0 && !tenure.bars(at, at) && !rivers.is_water(at) && apart && rng.unit() > height / 1800.0 {
            let people = (60.0 / rng.unit().max(0.004)).round();
            places.push(Place { id: TownId(places.len() as u32), at, people });
        }
    }
    let mut rules = RoadRules::default();
    if let Ok(rounds) = std::env::var("WEAR") {
        rules.wear_rounds = rounds.parse().expect("a number of rounds");
    }
    let start = Instant::now();
    let roads = Roads::lay(&places, &ground, rivers, tenure, half, &rules);
    println!("{count} places joined in {:.2} s", start.elapsed().as_secs_f64());
    if std::env::var_os("ONLY_LAY").is_some() {
        return;
    }
    for class in [RoadClass::WagonRoad, RoadClass::CartTrack, RoadClass::PackTrail] {
        println!("{class:?}: {:.0} km", roads.length_of(class) / 1000.0);
    }
    // Bearings of chords of two kilometres, by how far they are from a compass point.
    let mut bins = [0.0; 9];
    for s in roads.stretches() {
        let mut from = s.line[0];
        for &at in &s.line {
            let chord = at - from;
            if chord.length() >= 2000.0 {
                let off = chord.y.atan2(chord.x).to_degrees().rem_euclid(45.0);
                bins[((off.min(45.0 - off) / 2.5) as usize).min(8)] += chord.length();
                from = at;
            }
        }
    }
    let all: f64 = bins.iter().sum();
    println!("bearings by 2.5 degrees from a compass point, per cent: {:.1?}", bins.map(|b| 100.0 * b / all));
    for kind in [CrossingKind::Ford, CrossingKind::Ferry] {
        let all: Vec<_> = roads.crossings().iter().filter(|c| c.kind == kind).collect();
        println!("{kind:?}: {}, {} shut for some months", all.len(), all.iter().filter(|c| c.months_shut() > 0).count());
    }
    let groups = roads.groups();
    println!("groups: {:?}", groups.iter().map(Vec::len).collect::<Vec<_>>());
    // Those the rest cannot reach: how much dry ground there is round each, up to a limit,
    // and what stands at the first shut step out of the ground its road could cover.
    for group in groups.iter().skip(1).take(8) {
        let at = places.iter().find(|p| p.id == group[0]).expect("a place").at;
        let (land, reached) = (island(at, &|at| dry(&ground, rivers, at)), place_alone(at, &ground, rivers));
        println!("  {} apart at {at:.0}: {land} km2 of dry ground round it, {reached} of them without crossing water", group.len());
    }
    let proposed = roads.proposed_places();
    println!("crossing places proposed: {}", proposed.len());
    for p in proposed.iter().take(5) {
        println!("  {:?}, {:.0} wagons a day, at {:.0}", p.reason, p.traffic, p.at);
    }
    for month in [5, 9] {
        // Neighbours in a straight line, who feel a river most.
        let mut all: Vec<(f64, TownId, TownId)> = Vec::new();
        let mut none = 0;
        for (i, p) in places.iter().enumerate() {
            for q in &places[i + 1..] {
                if p.at.distance(q.at) < 40_000.0 {
                    match roads.detour(p.id, q.id, month) {
                        Some(d) => all.push((d, p.id, q.id)),
                        None => none += 1,
                    }
                }
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let middle = all.get(all.len() / 2).map_or(0.0, |d| d.0);
        println!("month {month}, {} pairs within 40 km: middle detour {middle:.2}, {none} with no way", all.len());
        for &(d, a, b) in all.iter().take(3) {
            let route = roads.route(a, b, month).expect("a way");
            let (p, q) = (places[a.index()].at, places[b.index()].at);
            println!(
                "  {d:.1} times: {:.0} km for {:.0} km, {p:.0} to {q:.0}, {} crossings; water between: {:?}",
                route.length / 1000.0,
                p.distance(q) / 1000.0,
                route.crossings.len(),
                rivers.crossings(p, q).iter().map(|c| (c.kind, c.width.month(month) as i32, c.depth.month(month))).collect::<Vec<_>>()
            );
        }
    }

    if let Some(busy) = roads.crossings().iter().max_by(|a, b| a.traffic.total_cmp(&b.traffic)) {
        let start = Instant::now();
        let change = roads.if_bridged(busy.at, &ground, rivers, tenure).expect("water at a crossing");
        println!(
            "a bridge for the busiest crossing ({:.0} wagons a day, tried in {:.2} s): {} pairs nearer, {:.0} hours a day saved, {} crossings given up",
            busy.traffic,
            start.elapsed().as_secs_f64(),
            change.nearer.len(),
            change.hours_saved_a_day,
            change.given_up.len()
        );
    }

    let mut picture = Picture { half, pixels: Vec::with_capacity(PIXELS * PIXELS) };
    let step = 2.0 * half / PIXELS as f64;
    for z in 0..PIXELS {
        for x in 0..PIXELS {
            let at = DVec2::new((x as f64 + 0.5) * step - half, (z as f64 + 0.5) * step - half);
            let height = ground.height(at.x, at.y) as f64;
            let colour = if rivers.is_water(at) || height < 0.0 {
                [120.0, 160.0, 200.0]
            } else {
                let lit = (height - ground.height(at.x + step, at.y + step) as f64) / step * -3.0;
                let up = (height / 1600.0).clamp(0.0, 1.0);
                let shade = (1.0 + lit).clamp(0.6, 1.25);
                [(205.0 + 25.0 * up) * shade, (215.0 - 5.0 * up) * shade, (180.0 + 35.0 * up) * shade]
            };
            picture.pixels.push(colour.map(|c: f64| c.clamp(0.0, 255.0) as u8));
        }
    }
    let blue = |flow: f64| ((flow.sqrt() / 14.0).clamp(0.5, 3.0), [70, 120, 190]);
    if seed == 0 {
        // No rivers to draw.
    } else if let Some(real) = &real {
        for river in real.rivers() {
            for w in river.points.windows(2) {
                let (radius, colour) = blue(w[0].flow.mean() as f64);
                picture.line(w[0].at, w[1].at, radius, colour);
            }
        }
    } else {
        for &(a, b, flow, _) in own.beds.iter().flatten() {
            let (radius, colour) = blue(flow);
            picture.line(a, b, radius, colour);
        }
    }
    if held {
        let (centre, radius) = east.reserve();
        let rim = |n: usize| centre + DVec2::from_angle(n as f64 / 100.0 * std::f64::consts::TAU) * radius;
        (0..100).for_each(|n| picture.line(rim(n), rim(n + 1), 1.0, [60, 130, 60]));
        picture.line(DVec2::new(0.0, -half), DVec2::new(0.0, half), 0.7, [150, 150, 150]);
        picture.line(DVec2::new(0.0, 0.1 * half), DVec2::new(half, 0.1 * half), 0.7, [150, 150, 150]);
    }
    for class in [RoadClass::PackTrail, RoadClass::CartTrack, RoadClass::WagonRoad] {
        let (radius, colour) = match class {
            RoadClass::PackTrail => (0.5, [150, 110, 60]),
            RoadClass::CartTrack => (0.8, [120, 65, 20]),
            RoadClass::WagonRoad => (1.4, [150, 20, 10]),
        };
        for s in roads.stretches().iter().filter(|s| s.class == class) {
            s.line.windows(2).for_each(|w| picture.line(w[0], w[1], radius, colour));
        }
    }
    for c in roads.crossings() {
        let colour = if c.kind == CrossingKind::Ferry { [250, 230, 40] } else { [255, 255, 255] };
        picture.spot(c.at, 2.0, colour);
    }
    for p in &places {
        picture.spot(p.at, (p.people.sqrt() / 22.0).clamp(1.8, 6.0), [20, 20, 20]);
    }
    for p in &proposed {
        picture.spot(p.at, 5.0, [230, 0, 200]);
        picture.spot(p.at, 2.5, [255, 255, 255]);
    }
    png::write(&file, PIXELS, &picture.pixels);
}
