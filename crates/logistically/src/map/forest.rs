//! The map's forest: what grows where, by kind, with what has been cleared and cut, in the
//! same tints as the ground itself is drawn with far off (`ground/land.rs`).
//!
//! It is worked out with the land under it on a thread of its own, since a picture takes a
//! million looks at the forest, and again when the forest has changed.
use super::{Ground, Scene, each_pixel};
use crate::{
    diagram::Canvas,
    ground::land::{self, Kind, Land},
    palette,
};
use bevy::{math::{DVec2, Vec3}, prelude::*};
use logistically_land::{Biome, Woodland};

/// How much of the relief's light and shade the layer keeps.
const RELIEF: f32 = 0.7;
/// How much lighter it is than the ground itself, which is lit by the sun.
const LIT: f32 = 1.55;
/// How far forest darkens the plain map, where it is thickest.
const ON_THE_PLAIN: f32 = 0.42;
/// A kind has its place in the key if it is the most of this share of the land shown.
const WORTH_A_KEY: f32 = 0.004;
/// Kinds in the key that are no biome: fields, fresh cuttings and forest coming back.
const WORKED: [(Kind, &str, [f32; 3]); 3] = [
    (Kind::Fields, "Farms and clearings", palette::FIELDS),
    (Kind::Slash, "Cut over", palette::SLASH),
    (Kind::Regrowth, "Growing back", palette::SAPLINGS),
];
const KINDS: usize = Biome::COUNT + WORKED.len();
/// Stands for ground that is under water.
const WATER: u8 = u8::MAX;

/// What grows at each place a [`Ground`] has a height for.
pub struct Growth {
    colours: Vec<[f32; 3]>,
    /// Which line of the key each place is on: a biome by its number, then [`WORKED`].
    kinds: Vec<u8>,
}

fn number(kind: Kind) -> u8 {
    match kind {
        Kind::Wild(biome) => biome as u8,
        other => (Biome::COUNT + WORKED.iter().position(|(kind, ..)| *kind == other).unwrap_or(0)) as u8,
    }
}

fn colour(srgb: [f32; 3]) -> Vec3 {
    let [r, g, b, _] = palette::linear(srgb);
    Vec3::new(r, g, b)
}

/// The colour a kind has in the key: as it is where there is nothing else.
fn key_colour(n: usize) -> Vec3 {
    let Some(tint) = palette::BIOMES.get(n) else { return colour(WORKED[n - Biome::COUNT].2) };
    let covers = logistically_land::ForestRules::default().biomes[n].canopy;
    let open = colour(palette::GRASS).lerp(colour(tint.open), tint.bare);
    open.lerp(colour(tint.crowns), covers)
}

impl Growth {
    /// Looks at the forest at every place there is a height for, on several threads, and
    /// darkens the plain map's own `colours` where it stands. `light` is how the land is lit
    /// at each place.
    pub fn work_out(woods: &Woodland, corner: DVec2, step: f64, wide: usize, heights: &[f32], light: &[f32], plain: &mut [[f32; 3]]) -> Growth {
        let mut growth = Growth { colours: vec![[0.0; 3]; heights.len()], kinds: vec![WATER; heights.len()] };
        let rows = (heights.len() / wide).div_ceil(super::threads());
        let meadow = colour(palette::GRASS);
        std::thread::scope(|scope| {
            let bands = growth.colours.chunks_mut(rows * wide).zip(growth.kinds.chunks_mut(rows * wide)).zip(plain.chunks_mut(rows * wide));
            for (part, ((colours, kinds), plain)) in bands.enumerate() {
                scope.spawn(move || {
                    for i in 0..colours.len() {
                        let n = part * rows * wide + i;
                        let height = heights[n];
                        if height <= 0.0 {
                            continue;
                        }
                        let (col, row) = (n % wide, n / wide);
                        let rise = |a: usize, b: usize| (heights[a] - heights[b]) / step as f32;
                        let east = rise(n + usize::from(col + 1 < wide), n);
                        let south = rise(if n + wide < heights.len() { n + wide } else { n }, n);
                        let steepness = 1.0 - 1.0 / (1.0 + east * east + south * south).sqrt();
                        let at = corner + DVec2::new(col as f64, row as f64) * step;
                        let land: Land = land::look(woods, at.x, at.y, height, steepness, step as f32);
                        let lit = (1.0 + (light[n] / super::LAND_LIT - 1.0) * RELIEF) * LIT;
                        colours[i] = super::shown(land.flat(meadow) * lit);
                        kinds[i] = number(land.kind);
                        // Only in a country: a bare game's scattered woods are not on its map.
                        if woods.forest().is_some() {
                            let was = Vec3::from_array(plain[i]);
                            let trees = Vec3::from_array(super::shown(land.crowns * 1.8 * light[n]));
                            plain[i] = was.lerp(trees, land.canopy * ON_THE_PLAIN).to_array();
                        }
                    }
                });
            }
        });
        growth
    }
}

pub fn paint(scene: &Scene, canvas: &mut Canvas) {
    let Some(ground) = scene.ground.filter(|_| !scene.small) else { return };
    each_pixel(scene, canvas, ground, |canvas, x, y, cell| {
        if ground.growth.kinds[cell] != WATER {
            canvas.blend(x, y, ground.growth.colours[cell].map(|c| c * 255.0), 1.0);
        }
    });
}

/// The kinds of country that a map shows enough of to be worth a line of the key, the
/// commonest first, with the colour of each; what people have made of the land comes last.
fn kinds_shown(scene: &Scene, ground: &Ground) -> Vec<(&'static str, Color)> {
    /// Pixels between the places counted.
    const APART: f32 = 5.0;
    let mut counts = [0u32; KINDS];
    let mut all = 0;
    let (wide, high) = ((scene.size.x / APART) as usize, (scene.size.y / APART) as usize);
    for i in 0..wide * high {
        let at = scene.frame.to_ground(Vec2::new((i % wide) as f32 + 0.5, (i / wide) as f32 + 0.5) * APART, scene.size);
        if let Some(kind) = ground.at(at).map(|cell| ground.growth.kinds[cell]).filter(|kind| *kind != WATER) {
            counts[usize::from(kind)] += 1;
            all += 1;
        }
    }
    let worth = |n: &usize| counts[*n] as f32 > WORTH_A_KEY * all as f32;
    let mut biomes: Vec<usize> = (0..Biome::COUNT).filter(worth).collect();
    biomes.sort_by_key(|n| std::cmp::Reverse(counts[*n]));
    // Any at all of these tells something.
    let worked = (Biome::COUNT..KINDS).filter(|n| counts[*n] > 0);
    biomes
        .into_iter()
        .chain(worked)
        .map(|n| {
            let name = Biome::ALL.get(n).map_or_else(|| WORKED[n - Biome::COUNT].1, |biome| biome.name());
            let [r, g, b] = super::shown(key_colour(n) * LIT);
            (name, Color::srgb(r, g, b))
        })
        .collect()
}

/// Lays the key over the lower left corner of the map.
pub fn write_key(commands: &mut Commands, over: Entity, scene: &Scene) {
    const SWATCH: f32 = 12.0;
    let Some(ground) = scene.ground else { return };
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(super::SCALE_IN),
        bottom: px(super::SCALE_IN),
        padding: UiRect::axes(px(8), px(6)),
        flex_direction: FlexDirection::Column,
        row_gap: px(3),
        ..default()
    };
    let key = commands.spawn((node, BackgroundColor(palette::SHADE), Pickable::IGNORE, ChildOf(over))).id();
    for (name, colour) in kinds_shown(scene, ground) {
        commands.spawn((
            Node { align_items: AlignItems::Center, column_gap: px(6), ..default() },
            Pickable::IGNORE,
            ChildOf(key),
            children![
                (Node { width: px(SWATCH), height: px(SWATCH), ..default() }, BackgroundColor(colour), Pickable::IGNORE),
                (
                    Text::new(name),
                    TextFont::from_font_size(palette::TINY),
                    TextColor(palette::PAPER),
                    TextLayout::no_wrap(),
                    Pickable::IGNORE,
                ),
            ],
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_line_of_its_own_in_the_key() {
        let kinds = Biome::ALL.into_iter().map(Kind::Wild).chain(WORKED.map(|(kind, ..)| kind));
        let lines: Vec<u8> = kinds.map(number).collect();
        assert_eq!(lines, (0..KINDS as u8).collect::<Vec<_>>());
    }
}
