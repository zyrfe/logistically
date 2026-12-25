//! What the ground and the sea are made of: the materials `terrain_view.rs` draws with.
//!
//! The mesh says what kind of ground each vertex is ([`Weights`]); the shader in
//! `shaders/ground.wesl` turns that, the height and the slope at each pixel into grass,
//! woodland floor, rock, sand, worked earth or snow. Colours are in `palette.rs`; the
//! other numbers that set the look are at the top of each shader. The shaders are built
//! into the program, so nothing here depends on a file being present.
use crate::palette;
use bevy::{
    asset::embedded_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::{ShaderRef, load_shader_library},
};

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundExtension>;
pub type SeaMaterial = ExtendedMaterial<StandardMaterial, SeaExtension>;

/// The snow line today: half way up the old rule, by which snow came in from 650 to
/// 820 m, sooner or later by the same broad noise the shader still moves it by.
const SNOW_LINE: f32 = 690.0;
/// Snow lines closer than this, in metres, are drawn as the same one.
const SNOW_STEP: f32 = 0.5;
/// Stands for "everywhere" and "nowhere": beyond any height, noise included.
const OFF_THE_MAP: f32 = 100_000.0;

/// What kind of ground a vertex is, carried in the mesh's vertex colour. Whatever
/// follows from height and slope alone is left to the shader.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    /// How thickly wooded, 0 to 1.
    pub woods: f32,
    /// Lush (0) to dry (1), over kilometres.
    pub dry: f32,
    /// Whether the railway has dug here.
    pub dug: bool,
    /// Whether it has tipped here.
    pub filled: bool,
}

impl Weights {
    pub fn packed(self) -> [f32; 4] {
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        [self.woods, self.dry, flag(self.dug), flag(self.filled)]
    }
}

/// THE SNOW HOOK. The height in metres above which snow lies; `None` for no snow
/// anywhere. This is the one thing to set to draw snow from the climate: write to it as
/// often as every frame (`climate.snow_line(time, x, z)` where the camera looks fits it
/// as it stands) and [`feed_snow_line`] passes it to the shader, which breaks the line
/// up with noise and lets snow slide off steep ground.
///
/// It is one height for the whole view. To have it vary across the map, either give
/// `GroundUniform` a second height and a place to go with it, or carry a depth of snow
/// for each vertex: `build` in `terrain_view.rs` marks where that would be worked out,
/// and `lies` in `shaders/ground.wesl` is what it would replace.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct SnowLine(pub Option<f32>);

impl Default for SnowLine {
    fn default() -> Self {
        Self(Some(SNOW_LINE))
    }
}

impl SnowLine {
    fn height(self) -> f32 {
        match self.0 {
            // Snow to the sea is snow everywhere, not half of it on the beach.
            Some(line) if line <= 0.0 => -OFF_THE_MAP,
            Some(line) => line,
            None => OFF_THE_MAP,
        }
    }
}

/// Must match `Ground` in `shaders/ground.wesl`.
#[derive(Clone, Debug, ShaderType)]
pub struct GroundUniform {
    lush: Vec4,
    grass: Vec4,
    olive: Vec4,
    straw: Vec4,
    soil: Vec4,
    litter: Vec4,
    canopy: Vec4,
    rock: Vec4,
    rock_dark: Vec4,
    rock_pale: Vec4,
    sand: Vec4,
    shingle: Vec4,
    seabed: Vec4,
    deep: Vec4,
    earth: Vec4,
    earth_dark: Vec4,
    earth_pale: Vec4,
    snow: Vec4,
    snow_line: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct GroundExtension {
    #[uniform(100)]
    look: GroundUniform,
}

impl MaterialExtension for GroundExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://logistically/shaders/ground.wesl".into()
    }

    // The ground casts no shadows and the game draws no prepass.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// Must match `Sea` in `shaders/sea.wesl`.
#[derive(Clone, Debug, ShaderType)]
pub struct SeaUniform {
    sky: Vec4,
    haze: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct SeaExtension {
    #[uniform(100)]
    look: SeaUniform,
}

impl MaterialExtension for SeaExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://logistically/shaders/sea.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

pub struct GroundPlugin;

impl Plugin for GroundPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "shaders/noise.wesl");
        embedded_asset!(app, "shaders/ground.wesl");
        embedded_asset!(app, "shaders/sea.wesl");
        app.init_resource::<SnowLine>()
            .add_plugins((
                MaterialPlugin::<GroundMaterial>::default(),
                MaterialPlugin::<SeaMaterial>::default(),
            ))
            .add_systems(Update, feed_snow_line);
    }
}

/// Passes the snow line on to the ground's material when it has moved.
fn feed_snow_line(line: Res<SnowLine>, mut materials: ResMut<Assets<GroundMaterial>>) {
    let height = line.height();
    let moved: Vec<_> = materials
        .iter()
        .filter(|(_, m)| (m.extension.look.snow_line - height).abs() > SNOW_STEP)
        .map(|(id, _)| id)
        .collect();
    for id in moved {
        if let Some(mut material) = materials.get_mut(id) {
            material.extension.look.snow_line = height;
        }
    }
}

pub fn ground_material() -> GroundMaterial {
    let c = |rgb| Vec4::from_array(palette::linear(rgb));
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.95,
            reflectance: 0.15,
            // Skirts face every way, and nothing is ever seen from underneath.
            cull_mode: None,
            ..default()
        },
        extension: GroundExtension {
            look: GroundUniform {
                lush: c(palette::LUSH_GRASS),
                grass: c(palette::GRASS),
                olive: c(palette::OLIVE_GRASS),
                straw: c(palette::DRY_GRASS),
                soil: c(palette::STONY_SOIL),
                litter: c(palette::LEAF_LITTER),
                canopy: c(palette::WOODS),
                rock: c(palette::ROCK),
                rock_dark: c(palette::DARK_ROCK),
                rock_pale: c(palette::PALE_ROCK),
                sand: c(palette::SAND),
                shingle: c(palette::SHINGLE),
                seabed: c(palette::SEABED),
                deep: c(palette::DEEP_WATER),
                earth: c(palette::EARTH),
                earth_dark: c(palette::DARK_EARTH),
                earth_pale: c(palette::PALE_EARTH),
                snow: c(palette::SNOW),
                snow_line: SnowLine::default().height(),
            },
        },
    }
}

pub fn sea_material() -> SeaMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: palette::WATER,
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.22,
            ..default()
        },
        extension: SeaExtension {
            look: SeaUniform {
                sky: palette::SKY.to_linear().to_vec4(),
                haze: palette::HAZE.to_linear().to_vec4(),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snow_line_covers_its_extremes() {
        assert_eq!(SnowLine::default().height(), SNOW_LINE);
        assert_eq!(SnowLine(Some(250.0)).height(), 250.0);
        assert!(SnowLine(Some(0.0)).height() < -10_000.0);
        assert!(SnowLine(None).height() > 10_000.0);
    }
}
