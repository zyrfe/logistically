//! What a piece of ground looks like from above by what stands on it: one answer for the
//! ground itself and for the map, so that both show the same country.
//!
//! The land's [`Woodland`] says what stands where; the tints are in `palette.rs`, under land
//! colours. Everything here is mixed by the share of the ground it covers and in linear
//! light, so that a wide piece of ground comes to the average of the small ones in it and a
//! forest is of one shade however coarsely it is looked at.
use crate::palette;
use bevy::math::Vec3;
use logistically_land::{Biome, StandState, Woodland};

/// Ground looked at in pieces wider than this, in metres, is taken as the share of it that
/// is in fields and cuttings; narrower, as the field or the block of forest it is in.
const BY_THE_FIELD: f32 = 150.0;
/// In pieces wider than this, what nature grew is averaged from so many places each way.
const MANY_FROM: f32 = 1_500.0;
const MANY: i32 = 2;
/// Cuttings are looked for no farther round a place than this, in metres: the search takes
/// in every square there, and from where coarser ground is drawn no cutting shows.
const CUTS_WITHIN: f32 = 2_048.0;
/// Ground is the rougher the more finely it is looked at: the mean slope of the ground measured
/// between points so many metres apart, against that between the nearest of these.
/// What grows on a hillside is decided by its slope, so without this a coarse look would
/// find marsh and grass where a fine one finds hill forest. Measured by a test below.
const SLOPE_SEEN: [(f32, f32); 11] = [
    (16.0, 1.0),
    (32.0, 0.989),
    (64.0, 0.966),
    (128.0, 0.927),
    (256.0, 0.871),
    (512.0, 0.792),
    (1_024.0, 0.683),
    (2_048.0, 0.544),
    (4_096.0, 0.389),
    (8_192.0, 0.248),
    (16_384.0, 0.160),
];
/// Trees so tall, in metres, look as rough and as dark as any.
const TALLEST: f32 = 45.0;
/// How much lighter than its biome's tint the lowest canopy is, and how much darker the
/// tallest.
const BY_HEIGHT: (f32, f32) = (1.10, 0.86);

/// The share of a bare game's woods that is evergreen: they are of every kind.
const BARE_GAME_EVERGREEN: f32 = 0.5;

/// What there is to see on a piece of ground. Colours are linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Land {
    /// The tops of the trees, and how much of the ground is under them, 0 to 1.
    pub crowns: Vec3,
    pub canopy: f32,
    /// The ground between the trees, and how far it is this rather than meadow.
    pub open: Vec3,
    pub bare: f32,
    /// How rough the canopy is, 0 to 1, by the height of its trees.
    pub rough: f32,
    /// The colour of the tops where snow lies, and the share of them still in leaf.
    pub winter: Vec3,
    pub evergreen: f32,
    /// The shares of the open ground that are farmland and fresh cuttings.
    pub fields: f32,
    pub slash: f32,
    /// The share of it, trees and all, that is fields and streets too small to be told apart
    /// at this grain, for the shader to scatter. Nought where they are seen one by one.
    pub scattered: f32,
    /// What it mostly is, for the map's key.
    pub kind: Kind,
}

/// What a piece of ground mostly is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Wild(Biome),
    Fields,
    Slash,
    Regrowth,
}

/// How much gentler the slopes look between points so many metres apart than between near
/// ones.
pub fn slope_seen(spacing: f32) -> f32 {
    let after = SLOPE_SEEN.iter().position(|(at, _)| *at >= spacing);
    match after {
        Some(0) => SLOPE_SEEN[0].1,
        Some(i) => {
            let ((low, a), (high, b)) = (SLOPE_SEEN[i - 1], SLOPE_SEEN[i]);
            a + (b - a) * (spacing / low).ln() / (high / low).ln()
        }
        None => SLOPE_SEEN[SLOPE_SEEN.len() - 1].1,
    }
}

fn colour(srgb: [f32; 3]) -> Vec3 {
    let [r, g, b, _] = palette::linear(srgb);
    Vec3::new(r, g, b)
}

/// The tints as linear colours, worked out once.
struct Tints {
    crowns: [Vec3; Biome::COUNT],
    open: [Vec3; Biome::COUNT],
    fields: Vec3,
    slash: Vec3,
    saplings: Vec3,
    twigs: Vec3,
}

static TINTS: std::sync::LazyLock<Tints> = std::sync::LazyLock::new(|| Tints {
    crowns: palette::BIOMES.map(|tint| colour(tint.crowns)),
    open: palette::BIOMES.map(|tint| colour(tint.open)),
    fields: colour(palette::FIELDS),
    slash: colour(palette::SLASH),
    saplings: colour(palette::SAPLINGS),
    twigs: colour(palette::TWIGS),
});

/// Its slope as it would be measured between points close together.
fn true_steepness(steepness: f32, spacing: f32) -> f32 {
    let seen = slope_seen(spacing);
    if seen >= 1.0 {
        return steepness;
    }
    let up = (1.0 - steepness).clamp(0.05, 1.0);
    let slope = (1.0 / (up * up) - 1.0).max(0.0).sqrt() / seen;
    1.0 - 1.0 / (1.0 + slope * slope).sqrt()
}

/// What is to be seen on the ground about a place, on a piece of it `spacing` metres wide.
/// `steepness` is one less the upward part of its normal, measured between points as far
/// apart as that. Whether it is under water is for the caller to know.
pub fn look(woods: &Woodland, x: f64, z: f64, height: f32, steepness: f32, spacing: f32) -> Land {
    let steepness = if woods.forest().is_some() { true_steepness(steepness, spacing) } else { steepness };
    if spacing <= MANY_FROM {
        return look_once(woods, x, z, height, steepness, spacing);
    }
    let part = spacing / MANY as f32;
    let off = |k: i32| f64::from((k as f32 + 0.5) * part - 0.5 * spacing);
    let places = (0..MANY * MANY).map(|n| look_once(woods, x + off(n % MANY), z + off(n / MANY), height, steepness, part));
    Land::mixed(places)
}

fn look_once(woods: &Woodland, x: f64, z: f64, height: f32, steepness: f32, spacing: f32) -> Land {
    let tints = &*TINTS;
    let by_the_field = spacing <= BY_THE_FIELD;
    let now = if by_the_field {
        woods.stand_at(x, z, height, steepness)
    } else {
        woods.stand_about(x, z, height, steepness, f64::from(spacing.min(CUTS_WITHIN)))
    };
    let natural = &now.natural;
    // The colours of its biomes, by how much of each kind of ground they have.
    let (mut crowns, mut open, mut bare) = (colour(palette::WOODS), Vec3::ZERO, 0.0);
    let mut evergreen = BARE_GAME_EVERGREEN;
    if let Some(forest) = woods.forest() {
        let mut covered = 1e-4;
        crowns *= covered;
        evergreen *= covered;
        for (n, share) in natural.mix.iter().enumerate().filter(|(_, share)| **share > 0.0) {
            // Weighed by how closely its trees stand, as the forest itself does.
            let under = share * forest.rules().biomes[n].canopy;
            crowns += tints.crowns[n] * under;
            evergreen += palette::BIOMES[n].evergreen * under;
            covered += under;
            let shows = share * palette::BIOMES[n].bare;
            open += tints.open[n] * shows;
            bare += shows;
        }
        crowns /= covered;
        evergreen /= covered;
        open /= bare.max(1e-4);
    }

    let (fields, cut) = if by_the_field {
        match now.state {
            StandState::Wild => (0.0, 0.0),
            StandState::Open => (1.0, 0.0),
            StandState::Stumps { .. } | StandState::Saplings { .. } | StandState::SecondGrowth { .. } => {
                (0.0, 1.0 - share_of(now.canopy, natural.canopy))
            }
        }
    } else {
        let open = woods.share_open(x, z);
        // What is missing of the canopy beyond what the fields have taken has been cut.
        (open, 1.0 - (share_of(now.canopy, natural.canopy) / (1.0 - 0.98 * open).max(0.02)).min(1.0))
    };
    // Only where there was forest does a cutting show.
    let slash = cut * natural.canopy * (1.0 - fields);
    // Young trees are brighter than old ones: an old burn's, and those of a cutting by how
    // far they have to go.
    let young = match now.state {
        StandState::Saplings { .. } => 0.85,
        StandState::SecondGrowth { .. } => 0.7 * (1.0 - share_of(now.stature, natural.stature)),
        _ => 0.45 * natural.gap,
    };
    crowns = crowns.lerp(tints.saplings, young);
    let tall = (now.stature / TALLEST).clamp(0.0, 1.0);
    crowns *= BY_HEIGHT.0 + (BY_HEIGHT.1 - BY_HEIGHT.0) * tall;

    // Both are shares of all the ground, and none of it is under trees.
    let clear = (1.0 - now.canopy).max(0.02);
    let [slash, farmed] = [slash, fields].map(|share| (share / clear).min(1.0));
    let kind = Kind::Wild(natural.biome);
    let mut land = Land {
        crowns,
        canopy: now.canopy,
        winter: tints.twigs.lerp(crowns, evergreen),
        evergreen,
        open,
        bare,
        rough: tall,
        fields: farmed,
        slash,
        scattered: if by_the_field { 0.0 } else { fields },
        kind,
    };
    land.lay(tints.slash, slash);
    land.lay(tints.fields, farmed);
    land.kind = match now.state {
        _ if fields >= 0.5 => Kind::Fields,
        StandState::Stumps { .. } => Kind::Slash,
        StandState::Saplings { .. } | StandState::SecondGrowth { .. } => Kind::Regrowth,
        _ => land.kind,
    };
    land
}

/// How much of what there was is left, 0 to 1.
fn share_of(now: f32, was: f32) -> f32 {
    if was > 1e-3 { (now / was).clamp(0.0, 1.0) } else { 1.0 }
}

impl Land {
    /// Turns a share of the open ground to a colour of its own.
    fn lay(&mut self, colour: Vec3, share: f32) {
        let left = self.bare * (1.0 - share);
        let bare = left + share;
        if bare > 0.0 {
            self.open = (self.open * left + colour * share) / bare;
        }
        self.bare = bare;
    }

    /// Several pieces of ground of the same size as one. It is of the first one's kind.
    fn mixed(pieces: impl Iterator<Item = Land>) -> Land {
        // Even ground without a tree has a colour for them, so that none is ever black.
        const LEAST: f32 = 1e-3;
        let (mut mixed, mut many) = (None, 0.0);
        let (mut under, mut shows, mut clear) = (0.0, 0.0, 0.0);
        for piece in pieces {
            let sum = mixed.get_or_insert(Land {
                crowns: Vec3::ZERO,
                canopy: 0.0,
                winter: Vec3::ZERO,
                evergreen: 0.0,
                open: Vec3::ZERO,
                bare: 0.0,
                rough: 0.0,
                fields: 0.0,
                slash: 0.0,
                scattered: 0.0,
                kind: piece.kind,
            });
            let (trees, ground) = (piece.canopy + LEAST, piece.bare * (1.0 - piece.canopy) + LEAST);
            sum.crowns += piece.crowns * trees;
            sum.winter += piece.winter * trees;
            sum.evergreen += piece.evergreen * trees;
            sum.open += piece.open * ground;
            (under, shows, clear) = (under + trees, shows + ground, clear + 1.0 - piece.canopy);
            sum.canopy += piece.canopy;
            sum.bare += piece.bare * (1.0 - piece.canopy);
            sum.rough += piece.rough;
            sum.fields += piece.fields;
            sum.slash += piece.slash;
            sum.scattered += piece.scattered;
            many += 1.0;
        }
        let mut mixed: Land = mixed.expect("some ground is looked at");
        mixed.crowns /= under;
        mixed.winter /= under;
        mixed.evergreen /= under;
        mixed.open /= shows;
        mixed.bare /= clear.max(LEAST);
        for share in [&mut mixed.canopy, &mut mixed.rough, &mut mixed.fields, &mut mixed.slash, &mut mixed.scattered] {
            *share /= many;
        }
        mixed
    }

    /// The bed of a lake, where nothing grows.
    pub fn bed() -> Land {
        let mud = colour(palette::SEABED);
        Land {
            crowns: mud,
            canopy: 0.0,
            winter: mud,
            evergreen: 0.0,
            open: mud,
            bare: 1.0,
            rough: 0.0,
            fields: 0.0,
            slash: 0.0,
            scattered: 0.0,
            kind: Kind::Wild(Biome::Marsh),
        }
    }

    /// The one colour it all comes to from far off, where meadow is of the colour given.
    pub fn flat(&self, meadow: Vec3) -> Vec3 {
        meadow.lerp(self.open, self.bare.clamp(0.0, 1.0)).lerp(self.crowns, self.canopy.clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use logistically_core::{Conditions, GameTime, Normals, Sky};
    use logistically_land::{Cover, Forest, Opening, Terrain, Want};
    use logistically_sim::{Commission, Grain};
    use std::sync::Arc;

    /// Weather for maple and hemlock, everywhere.
    struct Northern;

    impl Sky for Northern {
        fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
            Conditions::FAIR
        }

        fn normals(&self, _: f64, _: f64, _: f64) -> Normals {
            let temperature = [-6.0, -5.0, 0.0, 7.0, 14.0, 19.0, 22.0, 21.0, 16.0, 9.0, 3.0, -3.0];
            Normals { temperature, precipitation: [85.0; 12] }
        }
    }

    /// Rise over run at a place between points `apart` metres apart, as a patch of the ground
    /// has it, and its height.
    fn lie(land: &Terrain, x: f64, z: f64, apart: f64) -> (f32, f32) {
        let height = |x: f64, z: f64| {
            let sample = |v: f64| (v / f64::from(logistically_land::CELL)).round() as i32;
            land.untouched_sample(sample(x), sample(z))
        };
        let east = (height(x + apart, z) - height(x - apart, z)) / (2.0 * apart) as f32;
        let south = (height(x, z + apart) - height(x, z - apart)) / (2.0 * apart) as f32;
        ((east * east + south * south).sqrt(), height(x, z))
    }

    fn country(seed: u32) -> (Terrain, Cover) {
        let ground = Commission::of(seed, 1870, Grain::Preview).groundwork(&mut |_| ());
        (Terrain::open(seed), Cover::new(seed).with_forest(ground.forest()))
    }

    /// Prints what [`SLOPE_SEEN`] is made from.
    #[test]
    #[ignore = "a measurement"]
    fn how_much_gentler_slopes_look_from_afar() {
        for seed in [1870, 1880] {
            let land = Terrain::open(seed);
            let mean = |apart: f64| {
                let (mut sum, mut squares, mut many) = (0.0, 0.0, 0);
                for i in 0..20_000 {
                    let (x, z) = (f64::from(i % 141) * 6_101.0 - 430_000.0, f64::from(i / 141) * 6_037.0 - 430_000.0);
                    let (slope, height) = lie(&land, x, z, apart);
                    if height > 0.0 {
                        (sum, squares, many) = (sum + slope, squares + slope * slope, many + 1);
                    }
                }
                (sum / many as f32, (squares / many as f32).sqrt())
            };
            let near = mean(16.0);
            for level in 0..14 {
                let apart = f64::from(2 << level);
                let (even, square) = mean(apart);
                println!("seed {seed}, {apart} m: {:.3} of the mean slope, {:.3} of its square", even / near.0, square / near.1);
            }
        }
    }

    /// The average of the flat colours of the ground over the same stretches of country.
    fn shade(land: &Terrain, woods: &Woodland, low: f64, across: f64, spacing: f64) -> (Vec3, f32) {
        let side = ((across / spacing) as i32).min(64);
        let step = across / f64::from(side);
        let (mut sum, mut canopy, mut many) = (Vec3::ZERO, 0.0, 0.0);
        for n in 0..side * side {
            let (x, z) = (low + f64::from(n % side) * step, low + f64::from(n / side) * step);
            let (slope, height) = lie(land, x, z, spacing);
            if height > 0.0 {
                let look = look(woods, x, z, height, 1.0 - 1.0 / (1.0 + slope * slope).sqrt(), spacing as f32);
                (sum, canopy, many) = (sum + look.flat(colour(palette::GRASS)), canopy + look.canopy, many + 1.0);
            }
        }
        (sum / many, canopy / many)
    }

    #[test]
    #[ignore = "founds a country"]
    fn a_forest_is_of_one_shade_however_coarsely_it_is_drawn() {
        for seed in [1870, 1880] {
            let (land, cover) = country(seed);
            for low in [-400_000.0, -150_000.0, 100_000.0] {
                let shades: Vec<(f64, (Vec3, f32))> = (1..12)
                    .map(|level| f64::from(2 << level))
                    .map(|spacing| (spacing, shade(&land, cover.woodland(), low, 262_144.0, spacing)))
                    .collect();
                for (spacing, (colour, canopy)) in &shades {
                    println!("seed {seed}, from {low}, {spacing} m: {:.4} {canopy:.3}", colour);
                }
                let (first, canopy) = shades[2].1;
                for (spacing, (colour, under)) in &shades {
                    assert!((*colour - first).abs().max_element() < 0.012, "{spacing} m: {colour} against {first}");
                    assert!((under - canopy).abs() < 0.06, "{spacing} m: {under} under canopy against {canopy}");
                }
            }
        }
    }

    #[test]
    fn a_clearing_shows_near_by_and_lightens_what_is_far() {
        let land = Terrain::new(7);
        let mut cover = Cover::new(7).with_forest(Arc::new(Forest::new(7, &Northern)));
        let at = (0..400)
            .map(|n| (f64::from(n % 20) * 1_000.0, f64::from(n / 20) * 1_000.0))
            .find(|(x, z)| {
                let (_, height) = lie(&land, *x, *z, 16.0);
                height > 5.0 && cover.woodland().stand_at(*x, *z, height, 0.0).canopy > 0.5
            })
            .expect("a wood");
        let (_, height) = lie(&land, at.0, at.1, 16.0);
        let seen = |cover: &Cover, spacing: f32| look(cover.woodland(), at.0, at.1, height, 0.0, spacing);
        let before = [2.0, 512.0].map(|spacing| seen(&cover, spacing));
        cover.fell(&land, at.into(), 2_000.0, Want::Hectares(20.0), 1870, false);
        let after = [2.0, 512.0].map(|spacing| seen(&cover, spacing));
        assert_eq!((after[0].kind, after[0].canopy), (Kind::Slash, 0.0));
        assert!(after[1].canopy < before[1].canopy && after[1].canopy > 0.0, "{:?} from {:?}", after[1], before[1]);
        assert!(after[1].slash > 0.1);

        cover.set_openings(vec![Opening { middle: at.into(), radius: 900.0, cleared: 1.0 }]);
        for spacing in [2.0, 512.0] {
            let town = seen(&cover, spacing);
            assert!(town.kind == Kind::Fields && town.canopy < 0.05 && town.fields > 0.99, "{town:?}");
        }
    }

    #[test]
    fn a_bare_game_has_the_old_woods() {
        let cover = Cover::new(7);
        for n in 0..500 {
            let (x, z) = (f64::from(n) * 731.0, f64::from(n % 23) * 977.0);
            let land = look(cover.woodland(), x, z, 100.0, 0.01, 2.0);
            assert_eq!(land.canopy, logistically_land::cover::woods(x, z, 100.0, 0.01));
            assert_eq!(land.bare, 0.0);
        }
    }
}
