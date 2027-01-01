//! Colours, in one place. The arrays are sRGB, as picked by eye; [`linear`] converts
//! one for use as a vertex colour.
use bevy::prelude::*;

pub const SKY: Color = Color::srgb(0.62, 0.74, 0.86);
pub const HAZE: Color = Color::srgb(0.70, 0.78, 0.86);
pub const WATER: Color = Color::srgb(0.07, 0.22, 0.28);
pub const PAPER: Color = Color::srgb(0.95, 0.93, 0.87);
pub const SHADE: Color = Color::srgba(0.045, 0.065, 0.055, 0.82);
pub const LABEL: Color = Color::srgba(0.045, 0.065, 0.055, 0.82);

// The interface is a railway office of the time: bottle-green panels edged in brass,
// with cream ink. Brass is kept for what is chosen, what leads, and the rules between
// matters, so that it always means something.
/// Behind text that must be read whatever the world behind it looks like: reports, bars.
pub const SOLID: Color = Color::srgb(0.066, 0.094, 0.082);
/// The bars along the top, a shade under the panels below them.
pub const BAR: Color = Color::srgb(0.047, 0.068, 0.059);
/// Sunk into a panel: a field typed into, the bed a row of joined buttons lies in.
pub const WELL: Color = Color::srgb(0.035, 0.052, 0.045);
pub const BRASS: Color = Color::srgb(0.82, 0.68, 0.38);
pub const BRASS_LIT: Color = Color::srgb(0.95, 0.83, 0.55);
/// Brass in shadow: the edge of a panel, and the rule under its name.
pub const EDGE: Color = Color::srgb(0.42, 0.36, 0.22);
/// Words on brass.
pub const ON_BRASS: Color = Color::srgb(0.09, 0.07, 0.03);
pub const BUTTON: Color = Color::srgb(0.145, 0.205, 0.175);
pub const BUTTON_LIT: Color = Color::srgb(0.215, 0.300, 0.255);
pub const BUTTON_EDGE: Color = Color::srgb(0.25, 0.32, 0.28);
/// A button whose thing is the one in use, at rest and under the pointer.
pub const CHOSEN: Color = Color::srgb(0.30, 0.255, 0.13);
pub const CHOSEN_LIT: Color = Color::srgb(0.38, 0.32, 0.17);
/// Every other line of a table, a line that is picked, and a rule between parts.
// (Colours are mixed in linear light, where a little white over so dark a ground is a
// strong grey: the stripe is a green, and very thin.)
pub const STRIPE: Color = Color::srgba(0.57, 0.72, 0.63, 0.02);
pub const PICKED: Color = Color::srgba(0.82, 0.68, 0.38, 0.22);
pub const RULE: Color = Color::srgb(0.21, 0.26, 0.23);
/// A button that can do nothing just now, and the words on it.
pub const BUTTON_OFF: Color = Color::srgb(0.09, 0.12, 0.105);
pub const FAINT: Color = Color::srgb(0.45, 0.48, 0.44);
/// Good news in a panel: gentler than the green drawn on the ground.
pub const GOOD: Color = Color::srgb(0.56, 0.84, 0.52);

// Sizes of type, in points, and nothing between them.
pub const TITLE: f32 = 20.0;
pub const HEAD: f32 = 12.0;
pub const BODY: f32 = 15.0;
pub const SMALL: f32 = 14.0;
pub const TINY: f32 = 12.0;
/// How wide a letter is as a share of its height, taking one with another. Figures are
/// all of one width, a little under this, so a column of them lines up.
pub const LETTER: f32 = 0.5;

// The ground of the map's own charts, and the lines and bars on every chart in the order
// they are given out, chosen to be told apart by the colour-blind.
pub const CHART: [f32; 3] = [0.098, 0.098, 0.098];
pub const SERIES: [[f32; 3]; 3] = [[0.200, 0.549, 0.929], [0.906, 0.400, 0.141], [0.0, 0.659, 0.533]];

// The ground, as `ground.rs` hands it to the shader. Grass runs from lush to dry.
pub const LUSH_GRASS: [f32; 3] = [0.21, 0.29, 0.12];
pub const GRASS: [f32; 3] = [0.30, 0.37, 0.17];
pub const OLIVE_GRASS: [f32; 3] = [0.40, 0.40, 0.21];
pub const DRY_GRASS: [f32; 3] = [0.57, 0.50, 0.31];
pub const STONY_SOIL: [f32; 3] = [0.42, 0.36, 0.27];
pub const LEAF_LITTER: [f32; 3] = [0.22, 0.21, 0.12];
pub const WOODS: [f32; 3] = [0.15, 0.24, 0.10];
pub const ROCK: [f32; 3] = [0.44, 0.41, 0.37];
pub const DARK_ROCK: [f32; 3] = [0.28, 0.25, 0.23];
pub const PALE_ROCK: [f32; 3] = [0.61, 0.56, 0.48];
pub const SNOW: [f32; 3] = [0.93, 0.95, 0.97];
pub const RIVER: [f32; 3] = [0.17, 0.29, 0.31];
pub const LAKE: [f32; 3] = [0.10, 0.25, 0.32];
pub const SAND: [f32; 3] = [0.68, 0.61, 0.47];
pub const SHINGLE: [f32; 3] = [0.47, 0.43, 0.37];
pub const SEABED: [f32; 3] = [0.34, 0.38, 0.30];
pub const DEEP_WATER: [f32; 3] = [0.05, 0.19, 0.25];
pub const EARTH: [f32; 3] = [0.43, 0.34, 0.24];
pub const DARK_EARTH: [f32; 3] = [0.31, 0.24, 0.18];
pub const PALE_EARTH: [f32; 3] = [0.56, 0.47, 0.36];

// ---- Land colours -----------------------------------------------------------------------
//
// What grows on the ground, as it looks from above in full daylight: the ground far off
// (`ground/land.rs`), the trees drawn on it and the map's forest layer all go by these.

/// How one kind of country looks from above.
#[derive(Clone, Copy, Debug)]
pub struct BiomeTint {
    /// The tops of its trees, taken together with the shade between them.
    pub crowns: [f32; 3],
    /// The ground between them, and how far it is that rather than meadow grass, which has
    /// colours of its own above.
    pub open: [f32; 3],
    pub bare: f32,
    /// The share of its tree-tops that stay green when snow lies; the rest are [`TWIGS`].
    pub evergreen: f32,
}

const fn biome(crowns: [f32; 3], open: [f32; 3], bare: f32, evergreen: f32) -> BiomeTint {
    BiomeTint { crowns, open, bare, evergreen }
}

/// In the order of `logistically_land::Biome::ALL`.
pub const BIOMES: [BiomeTint; logistically_land::Biome::COUNT] = [
    // Northern: maple and beech with hemlock among them.
    biome([0.155, 0.235, 0.105], [0.30, 0.33, 0.16], 0.3, 0.4),
    // Boreal: near-black spruce.
    biome([0.09, 0.16, 0.11], [0.27, 0.29, 0.17], 0.6, 0.95),
    // Muskeg: stunted spruce over brown moss.
    biome([0.15, 0.20, 0.13], [0.29, 0.27, 0.17], 1.0, 0.9),
    // Marsh: sedge, alder and drowned trees.
    biome([0.20, 0.26, 0.13], [0.28, 0.31, 0.16], 1.0, 0.2),
    // Southern pine, yellower than the north.
    biome([0.23, 0.31, 0.13], [0.42, 0.40, 0.22], 0.7, 0.85),
    // Cypress swamp: grey-green over dark water.
    biome([0.20, 0.26, 0.17], [0.19, 0.21, 0.14], 1.0, 0.3),
    // Tall conifer: the darkest of all.
    biome([0.06, 0.13, 0.08], [0.24, 0.27, 0.15], 0.6, 0.98),
    // Savanna: gold-green grass under scattered oaks.
    biome([0.25, 0.29, 0.13], [0.55, 0.51, 0.27], 0.85, 0.05),
    // Prairie: tan and pale green.
    biome([0.27, 0.32, 0.15], [0.60, 0.56, 0.35], 0.9, 0.05),
    // Riverside timber.
    biome([0.21, 0.31, 0.13], [0.45, 0.45, 0.24], 0.8, 0.02),
    // Chaparral: grey-olive brush.
    biome([0.33, 0.34, 0.21], [0.52, 0.45, 0.30], 1.0, 0.95),
    // Juniper: grey-green dots on tan.
    biome([0.25, 0.30, 0.22], [0.62, 0.53, 0.37], 1.0, 1.0),
    // Desert scrub.
    biome([0.45, 0.42, 0.29], [0.69, 0.59, 0.43], 1.0, 0.9),
    // Above the tree line.
    biome([0.30, 0.32, 0.22], [0.47, 0.46, 0.38], 1.0, 0.8),
];
/// Farmland, a fresh cutting (slash and stumps), and trees coming back, whatever the biome.
pub const FIELDS: [f32; 3] = [0.425, 0.465, 0.24];
pub const SLASH: [f32; 3] = [0.42, 0.34, 0.23];
pub const SAPLINGS: [f32; 3] = [0.36, 0.48, 0.17];
/// Leafless woods over snow.
pub const TWIGS: [f32; 3] = [0.33, 0.29, 0.25];

pub const BALLAST: [f32; 3] = [0.58, 0.56, 0.53];
pub const SLEEPER: [f32; 3] = [0.30, 0.21, 0.14];
pub const RAIL: [f32; 3] = [0.30, 0.29, 0.30];
pub const RAIL_TOP: [f32; 3] = [0.78, 0.79, 0.82];

pub const PLAN: Color = Color::srgb(1.0, 0.85, 0.2);
pub const FREE_END: Color = Color::srgb(0.3, 0.95, 1.0);
pub const RAILHEAD: Color = Color::srgb(1.0, 0.5, 0.1);
pub const CUT: Color = Color::srgb(1.0, 0.35, 0.15);
pub const FILL: Color = Color::srgb(0.3, 0.55, 1.0);
pub const LEVEL: Color = Color::srgb(0.35, 0.95, 0.4);
pub const SELECTED: Color = Color::srgb(1.0, 1.0, 1.0);
pub const PROSPECT: Color = Color::srgb(1.0, 0.85, 0.2);
pub const OURS: Color = Color::srgb(1.0, 0.85, 0.2);
pub const BUILT_ON: Color = Color::srgb(0.85, 0.82, 0.76);
pub const HOMES: Color = Color::srgb(0.45, 0.85, 0.45);
pub const TRADE: Color = Color::srgb(0.4, 0.65, 1.0);
pub const INDUSTRY: Color = Color::srgb(1.0, 0.55, 0.2);
pub const CIVIC: Color = Color::srgb(0.9, 0.9, 0.95);
pub const REACH: Color = Color::srgba(0.3, 0.95, 1.0, 0.6);
pub const TRESTLE: Color = Color::srgb(0.95, 0.75, 0.45);
pub const TUNNEL: Color = Color::srgb(0.75, 0.45, 0.95);
pub const WRONG: Color = Color::srgb(1.0, 0.1, 0.3);

// Planning: track that is only planned, and fill that has to be brought in to build it,
// the same on the map as in the panel, with the words that go on that colour.
pub const DRAFT: Color = Color::srgb(0.62, 0.85, 1.0);
pub const BROUGHT: Color = Color::srgb(1.0, 0.42, 0.75);
pub const ON_BROUGHT: Color = Color::srgb(0.12, 0.02, 0.08);
pub const WARN: Color = Color::srgb(1.0, 0.66, 0.30);
pub const QUIET: Color = Color::srgb(0.70, 0.70, 0.64);

/// An sRGB colour as a linear vertex colour.
pub fn linear(c: [f32; 3]) -> [f32; 4] {
    let channel = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    [channel(c[0]), channel(c[1]), channel(c[2]), 1.0]
}
