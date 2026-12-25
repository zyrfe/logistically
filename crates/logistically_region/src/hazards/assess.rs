//! Walking a line and gathering what bears on it.
use super::relief::{self, Relief, cell_of};
use super::river::{shape, Floods};
use super::season::{Place, Spot};
use super::*;
use crate::waters::WaterKind;
use std::collections::HashMap;

/// Metres across the squares, and of height, over which one place's weather serves.
const PLACE: [f64; 2] = [8_000.0, 100.0];
/// Stations from one look at the rivers near by to the next.
const RIVER_STEP: usize = 2;

type PlaceKey = (i32, i32, i32);

/// The places whose weather has been reckoned.
#[derive(Clone, Debug, Default)]
pub(super) struct Places {
    names: HashMap<PlaceKey, usize>,
    pub all: Vec<Place>,
}

impl Places {
    /// The weather of the square of country and the band of height a point lies in.
    pub fn at(&mut self, sky: &dyn Sky, at: DVec2, elevation: f64, rules: &Rules) -> usize {
        self.within(sky, at, elevation, PLACE, rules)
    }

    pub fn within(&mut self, sky: &dyn Sky, at: DVec2, elevation: f64, [across, band]: [f64; 2], rules: &Rules) -> usize {
        let key = ((at.x / across).floor() as i32, (at.y / across).floor() as i32, (elevation / band).floor() as i32);
        *self.names.entry(key).or_insert_with(|| {
            let middle = |i: i32, size: f64| (i as f64 + 0.5) * size;
            let spot = Spot { x: middle(key.0, across), z: middle(key.1, across), elevation: middle(key.2, band) };
            self.all.push(Place::of(spot, &sky.normals(spot.x, spot.z, spot.elevation), rules));
            self.all.len() - 1
        })
    }
}

/// The hazards of a neighbourhood, kept from one assessment to the next. It holds the
/// ground as it was first read: make a new one, or [`Survey::forget`], if the ground, the
/// sky or the waters change. Building a line does not change slopes 64 m across enough to
/// matter.
#[derive(Clone, Debug)]
pub struct Survey {
    pub(super) rules: Rules,
    relief: Relief,
    places: Places,
    rivers: HashMap<([u8; 12], usize), Floods>,
}

/// One point of the line.
#[derive(Clone, Copy, Debug)]
struct Station {
    along: f64,
    at: DVec2,
    /// Metres above the sea of the ground and of the formation.
    ground: f64,
    level: f64,
    cut: f64,
    rock: Option<bool>,
    carried: Option<Carried>,
    surveyed: bool,
    place: usize,
}

impl Station {
    fn bank(&self) -> f64 {
        (self.level - self.ground).max(0.0)
    }
}

/// Something met at a station.
#[derive(Clone, Copy, Debug)]
struct Hit {
    station: usize,
    /// Strikes a year for each unit of the place's yearly trigger; for a river, the flood
    /// that reaches the line as a multiple of bank-full.
    weight: f64,
    source: Met,
}

#[derive(Clone, Copy, Debug)]
enum Met {
    Slope(u32),
    Here,
    River { at: DVec2, place: usize, shape: [u8; 12] },
}

/// How a stretch's strikes follow from its stations'.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Together {
    /// Each station brings its own.
    Added,
    /// They all suffer the same one: the worst speaks for all.
    Shared,
}

impl Survey {
    pub fn new(rules: Rules) -> Survey {
        Survey { rules, relief: Relief::default(), places: Places::default(), rivers: HashMap::new() }
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// Drops everything kept.
    pub fn forget(&mut self) {
        *self = Survey::new(self.rules.clone());
    }

    /// Reads the ground round a line ahead of time, which is nearly all that a first
    /// assessment there costs.
    pub fn prepare(&mut self, points: &[DVec2], country: &Country) {
        let mut names = Vec::new();
        for leg in points.windows(2) {
            let parts = (leg[0].distance(leg[1]) / 1_000.0).ceil().max(1.0) as usize;
            for k in 0..=parts {
                names.extend(relief::sheets_within(leg[0].lerp(leg[1], k as f64 / parts as f64), self.rules.reach));
            }
        }
        names.sort_unstable();
        names.dedup();
        let Survey { rules, relief, places, .. } = self;
        for name in names {
            relief.trace_sheet(country, name, rules, &mut |at, height| {
                let id = places.at(country.sky, at, height, rules);
                (id, places.all[id].clone())
            });
        }
    }

    /// The hazards along a line, with the protections it has.
    pub fn assess(&mut self, line: &Line, country: &Country) -> Assessment {
        let mut hazards = self.hazards(line, country, None);
        for hazard in &mut hazards {
            let kept = kept(hazard.kind, hazard.from, hazard.to, &line.protections, &self.rules) as f32;
            hazard.months = ByMonth(hazard.bare.0.map(|m| m * kept));
        }
        hazards.sort_by(|a, b| a.from.total_cmp(&b.from).then(a.kind.cmp(&b.kind)).then(a.to.total_cmp(&b.to)));
        let length = line.length();
        Assessment { length, stretches: stretches(&hazards, length), hazards, protections: line.protections.clone() }
    }

    /// The hazards of a line as if unprotected; of one kind only, if one is named.
    pub(super) fn hazards(&mut self, line: &Line, country: &Country, only: Option<Kind>) -> Vec<Hazard> {
        let points: Vec<DVec2> = line.points.iter().map(|p| DVec2::from(*p)).collect();
        let stations = self.stations(&points, line, country);
        if stations.is_empty() {
            return Vec::new();
        }
        let wanted = |kinds: &[Kind]| only.is_none_or(|k| kinds.contains(&k));
        let mut found = Vec::new();
        if wanted(&[Kind::Avalanche, Kind::Slide, Kind::Rockfall]) {
            self.prepare(&points, country);
            self.slopes_above(&points, &stations, country, &mut found);
        }
        if wanted(&[Kind::CuttingSlip, Kind::CuttingRockfall]) {
            self.own_cuttings(&stations, country, &mut found);
        }
        if wanted(&[Kind::Flood, Kind::Scour, Kind::Washout, Kind::SoftGround]) {
            self.waters_beside(&points, &stations, country, &mut found);
        }
        if wanted(&[Kind::Drift]) {
            self.open_country(&stations, country, &mut found);
        }
        found.retain(|h: &Hazard| only.is_none_or(|k| h.kind == k) && h.bare_rate() >= self.rules.least_rate);
        found
    }

    fn stations(&mut self, points: &[DVec2], line: &Line, country: &Country) -> Vec<Station> {
        let mut out: Vec<Station> = Vec::new();
        let mut start = 0.0;
        for leg in points.windows(2) {
            let length = leg[0].distance(leg[1]);
            let parts = (length / self.rules.step).ceil() as usize;
            for k in 0..parts {
                let t = (k as f64 + 0.5) / parts as f64;
                let (along, at) = (start + t * length, leg[0].lerp(leg[1], t));
                let ground = country.ground.height(at.x, at.y) as f64;
                let section = line.sections.iter().find(|s| s.from <= along && along < s.to);
                let level = section.map_or(ground, |s| {
                    let t = ((along - s.from) / (s.to - s.from).max(1e-6)) as f32;
                    (s.level[0] + (s.level[1] - s.level[0]) * t) as f64
                });
                out.push(Station {
                    along,
                    at,
                    ground,
                    level,
                    cut: section.map_or(0.0, |s| s.cut as f64),
                    rock: section.and_then(|s| s.rock),
                    carried: section.and_then(|s| s.carried),
                    surveyed: section.is_some(),
                    place: self.places.at(country.sky, at, ground, &self.rules),
                });
            }
            start += length;
        }
        out
    }

    // ---- Slopes above ------------------------------------------------------------------

    fn slopes_above(&mut self, points: &[DVec2], stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let mut hits: [Vec<Hit>; 3] = Default::default();
        // Where along the line each source was last met, so that a way that runs beside
        // the line counts once.
        let mut met: HashMap<u32, f64> = HashMap::new();
        let mut last: Option<relief::Cell> = None;
        let mut start = 0.0;
        for leg in points.windows(2) {
            let length = leg[0].distance(leg[1]);
            let parts = (length / 16.0).ceil().max(1.0) as usize;
            for k in 0..=parts {
                let t = k as f64 / parts as f64;
                let along = start + t * length;
                let at = leg[0].lerp(leg[1], t);
                let cell = cell_of(at);
                let Some(before) = last.replace(cell).map_or(Some(None), |b| (b != cell).then_some(Some(b))) else { continue };
                // No way down can slip between two squares that meet only at a corner.
                let corner = before.filter(|b| b.0 != cell.0 && b.1 != cell.1).map(|b| (b.0, cell.1));
                let station = stations.partition_point(|s| s.along < along).min(stations.len() - 1);
                let s = stations[station];
                let height = s.level - s.ground;
                for square in corner.into_iter().chain([cell]) {
                    let mut passing = Vec::new();
                    self.relief.passing(country.ground, square, at, &self.rules, |source, share| passing.push((source, share)));
                    for (id, share) in passing {
                        if met.insert(id, along).is_some_and(|at| along - at < 500.0) {
                            continue;
                        }
                        let source = &self.relief.sources[id as usize];
                        let exposed = match (s.carried, source.kind) {
                            (Some(Carried::Tunnel), _) => 0.0,
                            // What comes down goes under a high bridge, but for the blast
                            // and the deepest snow.
                            (Some(Carried::Bridge), Kind::Avalanche) if height > 15.0 => 0.3,
                            (Some(Carried::Bridge), Kind::Slide | Kind::Rockfall) if height > 8.0 => 0.1,
                            (None, Kind::Slide) => 1.0 + (s.cut / self.rules.toe).min(2.0),
                            _ => 1.0,
                        };
                        let kind = [Kind::Avalanche, Kind::Slide, Kind::Rockfall].iter().position(|k| *k == source.kind).unwrap_or(0);
                        hits[kind].push(Hit { station, weight: source.share * share * exposed, source: Met::Slope(id) });
                    }
                }
            }
            start += length;
        }
        for (kind, mut hits) in [Kind::Avalanche, Kind::Slide, Kind::Rockfall].into_iter().zip(hits) {
            hits.retain(|h| h.weight > 0.0);
            // Sources are numbered as they were read; their squares are always the same.
            let name = |h: &Hit| match h.source {
                Met::Slope(id) => self.relief.sources[id as usize].cell,
                _ => (0, 0),
            };
            hits.sort_by(|a, b| a.station.cmp(&b.station).then_with(|| name(a).cmp(&name(b))));
            self.gather(kind, Together::Added, &hits, stations, country, found);
        }
    }

    // ---- The line's own cuttings -------------------------------------------------------

    fn own_cuttings(&mut self, stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let (mut slips, mut falls) = (Vec::new(), Vec::new());
        for (station, s) in stations.iter().enumerate() {
            if s.cut < 1.5 || s.carried.is_some() {
                continue;
            }
            let slope = (country.ground.slope(s.at.x, s.at.y, 100.0) as f64).atan().to_degrees();
            let soil = country.earth.map_or_else(|| relief::guess(slope, &self.places.all[s.place]), |earth| earth(s.at)).soil as f64;
            let earth = match s.rock {
                Some(true) => 0.15,
                Some(false) => 1.0,
                None => (soil / s.cut).min(1.0),
            };
            let side = 0.2 + 0.8 * ((slope - 4.0) / 20.0).clamp(0.0, 1.0);
            let depth = (s.cut / 5.0).powf(self.rules.slip_power) * self.rules.step / 1_000.0 / 12.0;
            slips.push(Hit { station, weight: self.rules.slips * depth * side * earth, source: Met::Here });
            falls.push(Hit { station, weight: self.rules.cutting_rockfalls * depth * (1.0 - earth), source: Met::Here });
        }
        falls.retain(|h| h.weight > 0.0);
        self.gather(Kind::CuttingSlip, Together::Added, &slips, stations, country, found);
        self.gather(Kind::CuttingRockfall, Together::Added, &falls, stations, country, found);
    }

    // ---- Rivers, small watercourses and marsh ------------------------------------------

    fn floods(&mut self, shape: [u8; 12], place: usize) -> &Floods {
        let Survey { rivers, places, rules, .. } = self;
        rivers.entry((shape, place)).or_insert_with(|| Floods::of(shape, &places.all[place], rules))
    }

    /// The top of a river's banks, metres above the sea: if nobody has said, the lowest
    /// ground within 120 m of the point, looking across the river and not along it.
    fn bank_level(&self, at: DVec2, across: DVec2, country: &Country) -> f64 {
        if let Some(level) = country.banks.and_then(|banks| banks(at)) {
            return level as f64;
        }
        let mut lowest = country.ground.height(at.x, at.y);
        let across = across.normalize_or_zero();
        for k in -4..=4 {
            let p = at + across * (k as f64 * 30.0);
            lowest = lowest.min(country.ground.height(p.x, p.y));
        }
        lowest as f64
    }

    fn waters_beside(&mut self, points: &[DVec2], stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let mut bridges: Vec<(f64, f64)> = Vec::new();
        let mut start = 0.0;
        for leg in points.windows(2) {
            for crossing in country.waters.crossings(leg[0], leg[1]) {
                bridges.push((start + crossing.along, crossing.width.most() as f64));
                if crossing.kind == WaterKind::River && crossing.flow.most() > 0.0 {
                    self.scour(start + crossing.along, leg[1] - leg[0], &crossing, stations, country, found);
                }
            }
            start += leg[0].distance(leg[1]);
        }

        let (mut floods, mut marsh) = (Vec::new(), Vec::new());
        for (i, s) in stations.iter().enumerate() {
            if s.carried.is_some() || i % RIVER_STEP != 0 {
                continue;
            }
            // Where nothing is known of the works, a river is taken to be bridged.
            if !s.surveyed && bridges.iter().any(|(at, width)| (at - s.along).abs() < width / 2.0 + 60.0) {
                continue;
            }
            let near = country.waters.sources(s.at, self.rules.plain);
            let mut damp = false;
            for source in near.iter().take(4) {
                let level = match source.kind {
                    WaterKind::River if source.flow.most() > 0.0 => self.bank_level(source.at, s.at - source.at, country),
                    _ => country.ground.height(source.at.x, source.at.y) as f64,
                };
                damp = damp || (source.distance < self.rules.marsh_reach && s.ground - level < self.rules.marsh_above as f64);
                if source.kind != WaterKind::River || source.flow.most() <= 0.0 || s.level - level > 15.0 {
                    continue;
                }
                // Water has to come over whatever stands between.
                let looks = (source.distance / 60.0).ceil() as usize;
                let between = (1..looks).fold(s.ground, |most, k| {
                    let p = source.at.lerp(s.at, k as f64 / looks as f64);
                    most.max(country.ground.height(p.x, p.y) as f64)
                });
                let above = between.max(s.level - self.rules.freeboard as f64) - level;
                let place = self.places.at(country.sky, source.at, level + self.rules.catchment_above, &self.rules);
                let shape = shape(&source.flow);
                let rules = self.rules.clone();
                let river = self.floods(shape, place);
                let times = river.reaching(above, river.full_depth(source.flow.most() as f64, &rules), &rules);
                if river.rate(times).mean() as f64 * 12.0 >= rules.least_rate {
                    floods.push(Hit { station: i, weight: times, source: Met::River { at: source.at, place, shape } });
                }
            }
            let place = &self.places.all[s.place];
            let wet = place.yearly / (20.0 * place.mean_temperature + 140.0).max(140.0);
            if damp && wet >= self.rules.marsh_wet && country.ground.slope(s.at.x, s.at.y, 200.0) < self.rules.marsh_slope && s.cut < 1.0 {
                let weight = self.rules.sinkings * (s.bank() / 2.0).clamp(0.4, 3.0) * RIVER_STEP as f64 * self.rules.step / 1_000.0 / 12.0;
                marsh.push(Hit { station: i, weight, source: Met::Here });
            }
        }
        self.gather(Kind::SoftGround, Together::Added, &marsh, stations, country, found);
        self.gather(Kind::Flood, Together::Shared, &floods, stations, country, found);
        self.washes(stations, &bridges, country, found);
    }

    fn scour(&mut self, along: f64, way: DVec2, crossing: &crate::waters::Crossing, stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let station = stations.partition_point(|s| s.along < along).min(stations.len() - 1);
        let s = stations[station];
        if s.carried == Some(Carried::Tunnel) {
            return;
        }
        let bank = self.bank_level(crossing.at, way, country);
        let place = self.places.at(country.sky, crossing.at, bank + self.rules.catchment_above, &self.rules);
        let shape = shape(&crossing.flow);
        let rules = self.rules.clone();
        let river = self.floods(shape, place);
        // A deck too near the water goes before the footings do.
        let deck = river.reaching(s.level - 1.0 - bank, river.full_depth(crossing.flow.most() as f64, &rules), &rules);
        let times = if s.surveyed { rules.scour.min(deck) } else { rules.scour };
        let (bare, watch) = (trimmed(river.rate(times), &rules), river.watch(times));
        let half = (crossing.width.most() as f64 / 2.0).max(5.0);
        found.push(Hazard {
            kind: Kind::Scour,
            from: (along - half).max(0.0),
            to: (along + half).min(stations[stations.len() - 1].along + rules.step / 2.0),
            at: crossing.at.into(),
            origin: Origin { at: [crossing.at.x, crossing.at.y, bank], ..Origin::default() },
            months: bare,
            bare,
            damage: advice::damage(Kind::Scour, 2.0 * half, 2.0 * half),
            sure: if country.banks.is_some() && s.surveyed { Sureness::Good } else { Sureness::Rough },
            watch: Watch { river: Some(watch), expected: self.places.all[place].soaked, ..self.places.all[place].watch(Kind::Scour) },
        });
    }

    fn washes(&mut self, stations: &[Station], bridges: &[(f64, f64)], country: &Country, found: &mut Vec<Hazard>) {
        let aside = (150.0 / self.rules.step).round() as usize;
        for i in aside..stations.len().saturating_sub(aside) {
            let s = stations[i];
            let low = |j: usize| stations[j].ground > s.ground || (stations[j].ground == s.ground && j > i);
            if s.carried.is_some()
                || !(i - aside..=i + aside).all(|j| j == i || low(j))
                || stations[i - aside].ground.min(stations[i + aside].ground) < s.ground + 1.5
                || bridges.iter().any(|(at, width)| (at - s.along).abs() < width / 2.0 + 400.0)
            {
                continue;
            }
            // The bed is the lowest square close by.
            let here = cell_of(s.at);
            let mut bed = here;
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let next = (here.0 + dx, here.1 + dz);
                    if self.relief.height(country.ground, next) < self.relief.height(country.ground, bed) {
                        bed = next;
                    }
                }
            }
            let area = self.relief.catchment(country.ground, bed, self.rules.wash_area[1]);
            if area < self.rules.wash_area[0] {
                continue;
            }
            let dry = 1.0 + (self.rules.wash_dry - 1.0) * self.places.all[s.place].dryness();
            // The trigger averages more than 1 for an uneven month; this is the rate at 1.
            let weight = self.rules.washouts * dry * (area / 5.0).powf(self.rules.wash_power) / 12.0;
            self.gather(Kind::Washout, Together::Added, &[Hit { station: i, weight, source: Met::Here }], stations, country, found);
        }
    }

    // ---- Drifts ------------------------------------------------------------------------

    fn open_country(&mut self, stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let (mut cuttings, mut plains) = (Vec::new(), Vec::new());
        for (station, s) in stations.iter().enumerate() {
            let place = &self.places.all[s.place];
            if s.carried.is_some() || place.yearly_trigger(Kind::Drift) < 0.1 {
                continue;
            }
            let slope = country.ground.slope(s.at.x, s.at.y, 200.0);
            let wooded = country.earth.map(|earth| earth(s.at).wooded);
            let open = match wooded {
                Some(true) => 0.1,
                Some(false) => 1.0,
                None if place.warmest < 10.0 || place.yearly < 500.0 => 1.0,
                None => 0.3,
            } * (1.5 - slope as f64 / self.rules.open_slope as f64).clamp(0.0, 1.0);
            let deep = ((s.cut - self.rules.drift_cut[0]) / (self.rules.drift_cut[1] - self.rules.drift_cut[0])).clamp(0.0, 1.0);
            if deep > 0.0 {
                cuttings.push(Hit { station, weight: open * deep, source: Met::Here });
            } else {
                let level = self.rules.drift_level * (1.0 - s.bank() / self.rules.drift_bank).max(0.0);
                plains.push(Hit { station, weight: open * level, source: Met::Here });
            }
        }
        for mut hits in [cuttings, plains] {
            hits.retain(|h| h.weight > 0.01);
            self.gather(Kind::Drift, Together::Shared, &hits, stations, country, found);
        }
    }

    // ---- Stretches ---------------------------------------------------------------------

    /// Makes hazards of one kind out of what was met station by station.
    fn gather(&mut self, kind: Kind, together: Together, hits: &[Hit], stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let slopes = matches!(kind, Kind::Avalanche | Kind::Slide | Kind::Rockfall | Kind::CuttingSlip | Kind::CuttingRockfall);
        let longest = self.rules.longest[usize::from(!slopes)];
        let mut from = 0;
        while from < hits.len() {
            let along = |i: usize| stations[hits[i].station].along;
            let mut to = from + 1;
            while to < hits.len() && along(to) - along(to - 1) <= self.rules.gap {
                to += 1;
            }
            let parts = ((along(to - 1) - along(from)) / longest).ceil().max(1.0);
            let part = (along(to - 1) - along(from)) / parts;
            let begin = along(from);
            for k in 0..parts as usize {
                let end = if k + 1 == parts as usize { f64::INFINITY } else { begin + (k + 1) as f64 * part };
                let next = from + hits[from..to].partition_point(|h| stations[h.station].along < end);
                if next > from {
                    self.hazard(kind, together, &hits[from..next], stations, country, found);
                }
                from = next;
            }
        }
    }

    fn hazard(&mut self, kind: Kind, together: Together, hits: &[Hit], stations: &[Station], country: &Country, found: &mut Vec<Hazard>) {
        let half = self.rules.step / 2.0;
        let (first, last) = (stations[hits[0].station], stations[hits[hits.len() - 1].station]);
        let end = stations[stations.len() - 1].along + stations[0].along;
        let (from, to) = ((first.along - half).max(0.0), (last.along + half).min(end));
        let place_of = |hit: &Hit, relief: &Relief| match hit.source {
            Met::Slope(id) => relief.sources[id as usize].place,
            Met::Here => stations[hit.station].place,
            Met::River { place, .. } => place,
        };

        // Strikes in a year, and the hit that speaks for the stretch.
        let (mut rate, mut worst, mut most) = (0.0, hits[0], f64::MIN);
        for hit in hits {
            let strikes = match hit.source {
                Met::River { .. } => -hit.weight,
                _ => hit.weight * self.places.all[place_of(hit, &self.relief)].yearly_trigger(kind),
            };
            rate += strikes;
            if strikes > most {
                (most, worst) = (strikes, *hit);
            }
        }
        let place = place_of(&worst, &self.relief);
        let (bare, watch) = match worst.source {
            Met::River { shape, .. } => {
                let river = self.floods(shape, place);
                let (bare, chance) = (river.rate(worst.weight), river.watch(worst.weight));
                let weather = &self.places.all[place];
                (bare, Watch { river: Some(chance), expected: weather.soaked, ..weather.watch(kind) })
            }
            _ => {
                if together == Together::Shared {
                    // A short piece is missed by many drifts.
                    rate = rate / hits.len() as f64 * ((to - from) / 400.0).clamp(0.2, 1.0);
                }
                let weather = &self.places.all[place];
                let share = rate / weather.yearly_trigger(kind).max(1e-12);
                (ByMonth(weather.trigger(kind).0.map(|t| (t as f64 * share) as f32)), weather.watch(kind))
            }
        };
        let bare = trimmed(bare, &self.rules);
        if (bare.mean() as f64) * 12.0 < self.rules.least_rate {
            return;
        }

        let width = match worst.source {
            Met::Slope(id) => self.relief.sources[id as usize].width,
            _ => to - from,
        };
        let known = country.earth.is_some() || stations[worst.station].rock.is_some();
        let sure = match kind {
            Kind::Avalanche if bare.mean() * 12.0 > 0.05 => Sureness::Good,
            Kind::Slide | Kind::Rockfall | Kind::CuttingSlip | Kind::CuttingRockfall if !known => Sureness::Guess,
            Kind::Flood if country.banks.is_some() && stations[worst.station].surveyed => Sureness::Good,
            Kind::Flood if country.banks.is_none() && !stations[worst.station].surveyed => Sureness::Guess,
            Kind::SoftGround => Sureness::Guess,
            _ => Sureness::Rough,
        };
        found.push(Hazard {
            kind,
            from,
            to,
            at: stations[(hits[0].station + hits[hits.len() - 1].station) / 2].at.into(),
            origin: self.origin(hits, &worst, stations, country),
            months: bare,
            bare,
            damage: advice::damage(kind, width, to - from),
            sure,
            watch,
        });
    }

    fn origin(&mut self, hits: &[Hit], worst: &Hit, stations: &[Station], country: &Country) -> Origin {
        let plain = |p: DVec2| [p.x, p.y];
        match worst.source {
            Met::Here => {
                let s = stations[worst.station];
                Origin { at: [s.at.x, s.at.y, s.ground], ..Origin::default() }
            }
            Met::River { .. } => {
                // The river abreast of the middle of the stretch.
                let (at, across) = match hits[hits.len() / 2].source {
                    Met::River { at, .. } => (at, stations[hits[hits.len() / 2].station].at - at),
                    _ => (DVec2::ZERO, DVec2::ZERO),
                };
                let line = hits.iter().map(|h| stations[h.station].at);
                let river = hits.iter().rev().filter_map(|h| match h.source {
                    Met::River { at, .. } => Some(at),
                    _ => None,
                });
                let mut outline: Vec<[f64; 2]> = line.chain(river).map(plain).collect();
                outline.dedup();
                Origin { at: [at.x, at.y, self.bank_level(at, across, country)], outline, path: Vec::new() }
            }
            Met::Slope(id) => {
                let source = self.relief.sources[id as usize];
                let starts = hits.iter().filter_map(|h| match h.source {
                    Met::Slope(id) => Some(relief::middle_of(self.relief.sources[id as usize].cell)),
                    _ => None,
                });
                let outline = round(starts.collect()).into_iter().map(plain).collect();
                let line = stations[worst.station].at;
                let mut path: Vec<DVec2> = self.relief.way_down(country.ground, &source, &self.rules).0.into_iter().map(|p| p.0).collect();
                // As far as the line and a little over.
                let near = (0..path.len()).min_by(|a, b| path[*a].distance(line).total_cmp(&path[*b].distance(line))).unwrap_or(0);
                path.truncate(near + 3);
                let at = relief::middle_of(source.cell);
                Origin { at: [at.x, at.y, source.height], outline, path: path.into_iter().map(plain).collect() }
            }
        }
    }
}

/// Strikes with the months that hardly ever see one left out.
fn trimmed(months: ByMonth, rules: &Rules) -> ByMonth {
    let least = (months.mean() as f64 * 12.0 * rules.least_month) as f32;
    ByMonth(months.0.map(|m| if m < least { 0.0 } else { m }))
}

/// The ring round some points (Andrew's monotone chain), with half a square to spare.
fn round(points: Vec<DVec2>) -> Vec<DVec2> {
    let pad = relief::CELL / 2.0;
    let mut all: Vec<DVec2> =
        points.iter().flat_map(|p| [(-pad, -pad), (pad, -pad), (-pad, pad), (pad, pad)].map(|d| *p + DVec2::from(d))).collect();
    all.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    all.dedup();
    let side = |points: &mut dyn Iterator<Item = &DVec2>| {
        let mut ring: Vec<DVec2> = Vec::new();
        for p in points {
            while ring.len() > 1 && (ring[ring.len() - 1] - ring[ring.len() - 2]).perp_dot(*p - ring[ring.len() - 1]) <= 0.0 {
                ring.pop();
            }
            ring.push(*p);
        }
        ring.pop();
        ring
    };
    let mut ring = side(&mut all.iter());
    ring.extend(side(&mut all.iter().rev()));
    ring
}

/// The share of a hazard's strikes that get past the protections at one place.
pub(super) fn kept_at(kind: Kind, along: f64, protections: &[Protected], rules: &Rules) -> f64 {
    protections.iter().filter(|p| p.from <= along && along < p.to).map(|p| 1.0 - rules.removes(p.kind, kind)).product()
}

/// The same over a stretch, strikes falling evenly along it.
pub(super) fn kept(kind: Kind, from: f64, to: f64, protections: &[Protected], rules: &Rules) -> f64 {
    let mut cuts = vec![from, to];
    cuts.extend(protections.iter().flat_map(|p| [p.from, p.to]).filter(|c| *c > from && *c < to));
    cuts.sort_by(f64::total_cmp);
    let sum: f64 = cuts.windows(2).map(|c| (c[1] - c[0]) * kept_at(kind, (c[0] + c[1]) / 2.0, protections, rules)).sum();
    sum / (to - from).max(1e-9)
}

fn stretches(hazards: &[Hazard], length: f64) -> Vec<Stretch> {
    let mut cuts = vec![0.0, length];
    cuts.extend(hazards.iter().flat_map(|h| [h.from, h.to]).filter(|c| *c > 0.0 && *c < length));
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut out: Vec<Stretch> = Vec::new();
    for pair in cuts.windows(2) {
        let middle = (pair[0] + pair[1]) / 2.0;
        let on: Vec<usize> = (0..hazards.len()).filter(|i| hazards[*i].from <= middle && middle < hazards[*i].to).collect();
        let hours = on.iter().map(|i| hazards[*i].rate() * hazards[*i].damage.hours * (pair[1] - pair[0]) / hazards[*i].length()).sum();
        out.push(Stretch { from: pair[0], to: pair[1], hazards: on, hours });
    }
    out
}
