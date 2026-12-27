//! Colours, in one place. The arrays are sRGB, as picked by eye; [`linear`] converts
//! one for use as a vertex colour.
use bevy::prelude::*;

pub const SKY: Color = Color::srgb(0.62, 0.74, 0.86);
pub const HAZE: Color = Color::srgb(0.70, 0.78, 0.86);
pub const WATER: Color = Color::srgb(0.07, 0.22, 0.28);
pub const PAPER: Color = Color::srgb(0.95, 0.93, 0.88);
pub const SHADE: Color = Color::srgba(0.07, 0.08, 0.09, 0.78);
pub const BUTTON: Color = Color::srgb(0.24, 0.27, 0.30);
pub const LABEL: Color = Color::srgba(0.07, 0.08, 0.09, 0.78);
pub const BUTTON_LIT: Color = Color::srgb(0.36, 0.42, 0.47);

/// Behind text that must be read whatever the world behind it looks like: reports, bars.
pub const SOLID: Color = Color::srgb(0.07, 0.08, 0.09);
/// The bars along the top, a shade off the panels below them.
pub const BAR: Color = Color::srgb(0.11, 0.12, 0.14);
/// Every other line of a table, a line that is picked, and a rule between parts.
pub const STRIPE: Color = Color::srgba(1.0, 1.0, 1.0, 0.012);
pub const PICKED: Color = Color::srgba(0.20, 0.55, 0.93, 0.28);
pub const RULE: Color = Color::srgb(0.30, 0.31, 0.32);
/// A button that can do nothing just now, and the words on it.
pub const BUTTON_OFF: Color = Color::srgb(0.15, 0.16, 0.17);
pub const FAINT: Color = Color::srgb(0.48, 0.48, 0.46);

// Sizes of type, in points, and nothing between them.
pub const TITLE: f32 = 18.0;
pub const HEAD: f32 = 15.0;
pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 13.0;
pub const TINY: f32 = 12.0;
/// How wide a letter is as a share of its height: every letter of the typeface is.
pub const LETTER: f32 = 0.6;

// Lines and bars on charts, in the order they are given out. Checked on [`CHART`] to be
// told apart by the colour-blind.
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
pub const QUIET: Color = Color::srgb(0.68, 0.68, 0.65);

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
