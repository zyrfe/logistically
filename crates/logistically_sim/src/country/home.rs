//! Where the company of a country game begins: a small town near the middle of the map, on
//! the mainland, in a province that charters railways, with level ground for a terminal
//! beside it and other towns about it. The numbers are in
//! [`CountryRules`](crate::rules::CountryRules), under "Beginning in a country".
use super::waters::Water;
use super::{CountryPlace, Groundwork, words as said};
use crate::rules::{CountryRules, Rules};
use glam::DVec2;
use logistically_core::{Ground, TownId};
use logistically_land::Terrain;
use logistically_region::provinces::Standing;
use logistically_region::{Hydrology, Waters};
use std::collections::HashSet;
use std::f64::consts::PI;

/// The town a country game begins at, and why.
#[derive(Clone, PartialEq, Debug)]
pub struct HomeChoice {
    pub town: TownId,
    pub name: String,
    pub people: f64,
    /// Where the country has the town.
    pub place: DVec2,
    /// The middle of the company's first track, and which way it runs, in radians from east
    /// toward south.
    pub at: DVec2,
    pub heading: f64,
    /// "Province of Ashland".
    pub province: String,
    /// Metres from the middle of the map.
    pub from_middle: f64,
    /// People in the settlements within a day's wagon haul, its own not counted, and how
    /// many settlements there are within `CountryRules::home_neighbours_within`.
    pub people_in_haul: f64,
    pub neighbours: usize,
    /// How many times what is asked of a home had to be relaxed to find one, and that in a
    /// sentence if it was at all.
    pub relaxed: u32,
    pub words: Option<String>,
}

/// The land that can be walked to from a place, as far as it was looked at.
pub(super) struct Landmass {
    cells: HashSet<(i32, i32)>,
    look: f64,
}

impl Landmass {
    /// Spreads over dry land from a place, `reach` metres out at the most.
    pub fn about(ground: &Terrain, waters: &Hydrology, from: DVec2, reach: f64, look: f64) -> Landmass {
        let mut land = Landmass { cells: HashSet::new(), look };
        let start = land.cell(from);
        land.cells.insert(start);
        let mut edge = vec![start];
        while let Some((x, z)) = edge.pop() {
            for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                let at = DVec2::new(f64::from(next.0), f64::from(next.1)) * look;
                if at.distance(from) > reach || land.cells.contains(&next) {
                    continue;
                }
                if !ground.is_water(at.x, at.y) && !waters.is_water(at) {
                    land.cells.insert(next);
                    edge.push(next);
                }
            }
        }
        land
    }

    fn cell(&self, at: DVec2) -> (i32, i32) {
        let cell = (at / self.look).round();
        (cell.x as i32, cell.y as i32)
    }

    pub fn has(&self, at: DVec2) -> bool {
        self.cells.contains(&self.cell(at))
    }

    /// Square metres.
    fn area(&self) -> f64 {
        self.cells.len() as f64 * self.look * self.look
    }
}

/// The land a railway could be taken to from a place: dry ground, and what lies over water
/// no wider than a gang can bridge.
pub(super) fn by_rail(ground: &Terrain, from: DVec2, r: &CountryRules) -> Landmass {
    let look = r.rail_look;
    let mut land = Landmass { cells: HashSet::new(), look };
    let start = land.cell(from);
    land.cells.insert(start);
    let mut edge = vec![start];
    while let Some((x, z)) = edge.pop() {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let step = f64::from(dx * dx + dz * dz).sqrt() * look;
            // On over the water to the first dry ground beyond it. Between dry squares `n`
            // apart there are at least `n - 1` squares of water.
            for n in (1..).take_while(|n| f64::from(n - 1) * step <= r.rail_over_water) {
                let next = (x + dx * n, z + dz * n);
                let at = DVec2::new(f64::from(next.0), f64::from(next.1)) * look;
                if land.cells.contains(&next) || at.distance(from) > r.rail_reach {
                    break;
                }
                if !ground.is_water(at.x, at.y) {
                    land.cells.insert(next);
                    edge.push(next);
                    break;
                }
            }
        }
    }
    land
}

/// Metres between the low ground round a place and the high.
fn hills(ground: &Terrain, at: DVec2, r: &CountryRules) -> f64 {
    let (rings, ways) = (6, 16);
    let places = (1..=rings).flat_map(|ring| {
        let out = r.home_hills_within * f64::from(ring) / f64::from(rings);
        (0..ways).map(move |way| at + DVec2::from_angle(2.0 * PI * f64::from(way) / f64::from(ways)) * out)
    });
    let mut heights: Vec<f32> = places.map(|p| ground.height_at(p.x, p.y)).collect();
    heights.sort_by(f32::total_cmp);
    let tenth = heights.len() / 10;
    f64::from(heights[heights.len() - 1 - tenth] - heights[tenth])
}

/// The best ground for the company's first track beside a town: where its middle goes and
/// which way it runs. None if nowhere near is dry and level enough.
fn site(water: &Water, town: DVec2, track: f64, r: &CountryRules) -> Option<(DVec2, f64)> {
    let ground = water.ground;
    let look = r.home_site_look;
    let n = (r.home_site_reach / look) as i32;
    let mut places: Vec<DVec2> = (-n..=n)
        .flat_map(|z| (-n..=n).map(move |x| town + DVec2::new(f64::from(x), f64::from(z)) * look))
        .filter(|p| p.distance(town) <= r.home_site_reach)
        .collect();
    places.sort_by(|a, b| a.distance(town).total_cmp(&b.distance(town)));
    let half = track / 2.0;
    let mut best: Option<(f64, DVec2, f64)> = None;
    for at in places {
        // Nothing further off can beat what has been found.
        let off = at.distance(town) * r.home_site_apart;
        if best.is_some_and(|b| b.0 <= off) {
            break;
        }
        let here = ground.height_at(at.x, at.y);
        if here < r.home_site_height || water.wet(at, r.bank) {
            continue;
        }
        for step in 0..16 {
            let heading = PI * f64::from(step) / 16.0;
            let way = DVec2::from_angle(heading);
            let uneven = |out: f64| {
                let look = |p: DVec2| f64::from((ground.height_at(p.x, p.y) - here).abs());
                look(at + way * out).max(look(at - way * out))
            };
            let track = uneven(half / 2.0).max(uneven(half));
            if track > r.home_rough {
                continue;
            }
            // The way out matters less than the station.
            let score = off + track + 0.25 * uneven(half + r.home_spare);
            if best.is_some_and(|b| b.0 <= score) {
                continue;
            }
            let dry = |k: i32| !water.wet(at + way * (half + r.bank) * f64::from(k) / 4.0, r.bank);
            if (-4..=4).all(dry) {
                best = Some((score, at, heading));
            }
        }
    }
    best.map(|(_, at, heading)| (at, heading))
}

impl Groundwork {
    /// Where the company begins in this country. None if there is nowhere at all: a country
    /// with no town on dry level ground.
    pub fn home(&self) -> Option<HomeChoice> {
        let r = &self.rules;
        let track = logistically_land::Rules::default().starting_track;
        let own: Vec<&CountryPlace> = self.places.iter().filter(|p| !p.home).collect();
        let about = |at: DVec2, within: f64| {
            own.iter().filter(move |p| p.settlement.at != at && p.settlement.at.distance(at) <= within)
        };
        for relaxed in 0..=r.home_relaxed_most {
            let wider = r.home_relax.powi(relaxed as i32);
            let reach = r.home_from_middle * wider;
            let (least, most) = (r.home_people.0 / wider, r.home_people.1 * wider);
            let neighbours = r.home_neighbours.saturating_sub(relaxed as usize);
            let fits = own.iter().filter(|p| {
                let s = &p.settlement;
                s.at.length() <= reach && (least..=most).contains(&s.people) && about(s.at, r.home_neighbours_within).count() >= neighbours
            });
            let mut fits: Vec<(f64, &CountryPlace)> =
                fits.map(|p| (about(p.settlement.at, r.day_haul).map(|q| q.settlement.people).sum(), *p)).collect();
            fits.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
            let mut best: Option<HomeChoice> = None;
            for (most_people, place) in fits {
                // Some of those may turn out to live over the water, but there are no more.
                if best.as_ref().is_some_and(|b| b.people_in_haul >= most_people) {
                    break;
                }
                let at = place.settlement.at;
                let governed = self.provinces.at(at).filter(|p| p.standing != Standing::Unorganised);
                let Some(province) = governed else { continue };
                if hills(&self.cut, at, r) > r.home_hills * wider {
                    continue;
                }
                let land = Landmass::about(&self.ground, &self.waters, at, r.mainland_reach, r.mainland_look);
                let people_in_haul =
                    about(at, r.day_haul).filter(|q| land.has(q.settlement.at)).map(|q| q.settlement.people).sum();
                if land.area() < r.mainland_least / wider || best.as_ref().is_some_and(|b| b.people_in_haul >= people_in_haul) {
                    continue;
                }
                let Some((middle, heading)) = site(&self.water(), at, track, r) else { continue };
                let words = (relaxed > 0).then(|| {
                    format!(
                        "No town of {:.0} to {:.0} people within {:.0} km of the middle of the map would do, so one of {least:.0} to {most:.0} within {:.0} km was looked for.",
                        r.home_people.0, r.home_people.1, r.home_from_middle / 1e3, reach / 1e3,
                    )
                });
                best = Some(HomeChoice {
                    town: place.id,
                    name: place.name.clone(),
                    people: place.settlement.people,
                    place: at,
                    at: middle,
                    heading,
                    province: said::title(province),
                    from_middle: at.length(),
                    people_in_haul,
                    neighbours: about(at, r.home_neighbours_within).count(),
                    relaxed,
                    words,
                });
            }
            if best.is_some() {
                return best;
            }
        }
        None
    }
}

/// The day of the year a game begins on, and the sky over it.
pub(super) fn opening_sky(seed: u32, start_year: i32) -> logistically_climate::Climate {
    let rules = Rules::default();
    let (month, day) = rules.opening_day;
    let calendar = logistically_core::Calendar::starting(start_year, month, day);
    logistically_climate::Climate::new(u64::from(seed), calendar, rules.home_latitude)
}
