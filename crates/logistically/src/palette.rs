//! Colours, in one place. The arrays are sRGB, as picked by eye; [`linear`] converts
//! one for use as a vertex colour.
use bevy::prelude::*;

pub const SKY: Color = Color::srgb(0.62, 0.74, 0.86);
pub const HAZE: Color = Color::srgb(0.70, 0.78, 0.86);
pub const WATER: Color = Color::srgba(0.07, 0.22, 0.32, 0.88);
pub const PAPER: Color = Color::srgb(0.95, 0.93, 0.88);
pub const SHADE: Color = Color::srgba(0.07, 0.08, 0.09, 0.78);
pub const BUTTON: Color = Color::srgb(0.24, 0.27, 0.30);
pub const LABEL: Color = Color::srgba(0.07, 0.08, 0.09, 0.78);
pub const BUTTON_LIT: Color = Color::srgb(0.36, 0.42, 0.47);

pub const GRASS: [f32; 3] = [0.33, 0.45, 0.20];
pub const DRY_GRASS: [f32; 3] = [0.56, 0.54, 0.30];
pub const WOODS: [f32; 3] = [0.16, 0.29, 0.14];
pub const ROCK: [f32; 3] = [0.50, 0.47, 0.44];
pub const SNOW: [f32; 3] = [0.93, 0.95, 0.97];
pub const SAND: [f32; 3] = [0.76, 0.70, 0.52];
pub const SEABED: [f32; 3] = [0.30, 0.36, 0.33];
pub const EARTH: [f32; 3] = [0.50, 0.37, 0.24];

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

pub fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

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
