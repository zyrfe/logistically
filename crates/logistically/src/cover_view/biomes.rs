//! Finding a place of some kind of country, for a script to look at (`look:biome:NAME`).
use bevy::math::DVec2;
use logistically_core::Ground;
use logistically_land::{Biome, Footing, World, squares::SQUARE};

/// How far apart the places looked at are and how far from home they go, in metres. Swamps
/// and river banks are small: where the climate would bear them, so many places to a side
/// are looked at about each of these.
const WIDE: (f64, f64) = (1_500.0, 640_000.0);
const CLOSE: i32 = 4;
/// As much of a place, and of the ground this far off on each side of it, must be of the
/// kind asked for.
const SHARE: f32 = 0.6;
const ROUND: f64 = 350.0;
/// No more of the land about it than this may be fields or a town.
const OPEN: f32 = 0.15;
/// How far off the ground is looked at to tell a hollow, as the simulation does.
const HOLLOW: f64 = 100.0;

fn named(name: &str) -> Option<Biome> {
    let name = name.to_lowercase();
    let exactly = |biome: &Biome| format!("{biome:?}").to_lowercase() == name || biome.name().to_lowercase() == name;
    let begins = |biome: &Biome| biome.name().to_lowercase().starts_with(&name);
    Biome::ALL.into_iter().find(exactly).or_else(|| Biome::ALL.into_iter().find(begins))
}

/// The place nearest home that is of a biome, by its own name or the one a map gives it.
pub fn nearest(world: &World, name: &str) -> Result<DVec2, String> {
    let Some(wanted) = named(name) else {
        let all: Vec<String> = Biome::ALL.iter().map(|biome| format!("{biome:?}")).collect();
        return Err(format!("there is no such country; there are {}", all.join(", ")));
    };
    let woodland = world.cover.woodland();
    if woodland.forest().is_none() {
        return Err("a bare game has no biomes: it needs a --country".into());
    }
    let small = matches!(wanted, Biome::Muskeg | Biome::Marsh | Biome::CypressSwamp | Biome::Riverside);
    // Whether there would be any on the very ground for it: far quicker to tell than whether
    // there is.
    let bears = |at: DVec2| {
        let height = world.terrain.height_at(at.x, at.y).max(3.0);
        let river = if wanted == Biome::Riverside { 0.0 } else { f32::INFINITY };
        let ideal = Footing { height, slope: 0.0, hollow: 20.0, soil: 3.0, river };
        woodland.natural(at.x, at.y, &ideal).mix[wanted as usize] > SHARE
    };
    let share = |at: DVec2| {
        let height = world.terrain.height_at(at.x, at.y);
        if height < 3.0 || world.terrain.water_at(at.x, at.y).is_some() {
            return 0.0;
        }
        let slope = world.terrain.slope(at.x, at.y, 20.0);
        let river = || {
            let near = world.terrain.watercourses().and_then(|waters| waters.nearest_river(at, 2.0 * SQUARE));
            near.map_or(f32::INFINITY, |(_, river)| (river.at.distance(at) as f32 - 0.5 * river.width).max(0.0))
        };
        let around = || {
            let sides = [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y].map(|side| at + side * HOLLOW);
            sides.map(|p| world.terrain.height_at(p.x, p.y)).iter().sum::<f32>() / 4.0
        };
        let footing = if small {
            let soil = world.cover.geology().soil_depth(&world.terrain, at.x, at.y);
            Footing { height, slope, hollow: around() - height, soil, river: river() }
        } else {
            Footing { height, slope, hollow: 0.0, soil: 2.0, river: f32::INFINITY }
        };
        woodland.natural(at.x, at.y, &footing).mix[wanted as usize]
    };
    let fits = |at: DVec2| {
        share(at) > SHARE
            && woodland.share_open(at.x, at.y) < OPEN
            && (small || [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y].into_iter().all(|side| share(at + side * ROUND) > SHARE))
    };
    let (step, reach) = WIDE;
    let rings = (reach / step) as i32;
    for ring in 0..=rings {
        let round = (-ring..=ring).flat_map(|i| (-ring..=ring).map(move |j| (i, j))).filter(|(i, j)| i.abs().max(j.abs()) == ring);
        let found = round
            .map(|(i, j)| world.home + DVec2::new(i.into(), j.into()) * step)
            .filter(|at| at.abs().max_element() < logistically_land::WORLD_HALF - 5_000.0)
            .filter_map(|at| {
                if !small {
                    return fits(at).then_some(at);
                }
                let part = |n: i32| (f64::from(n) + 0.5) / f64::from(CLOSE) - 0.5;
                let about = (0..CLOSE * CLOSE).map(|n| at + DVec2::new(part(n % CLOSE), part(n / CLOSE)) * step);
                bears(at).then(|| about.into_iter().find(|at| fits(*at))).flatten()
            })
            .min_by(|a, b| a.distance(world.home).total_cmp(&b.distance(world.home)));
        if let Some(at) = found {
            return Ok(at);
        }
    }
    Err(format!("there is no {} within {:.0} km of home", wanted.name(), reach / 1_000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_is_known_by_either_name() {
        assert_eq!(named("tallconifer"), Some(Biome::TallConifer));
        assert_eq!(named("Oak savanna"), Some(Biome::Savanna));
        assert_eq!(named("boreal"), Some(Biome::Boreal));
        assert_eq!(named("jungle"), None);
    }
}
