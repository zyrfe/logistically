//! What the ground, the sea and the water inland are made of: the materials `terrain_view.rs` draws with.
//!
//! The mesh says what kind of ground each vertex is ([`Weights`]) and what stands on it
//! ([`land`]); the shader in
//! `shaders/ground.wesl` turns that, the height and the slope at each pixel into grass,
//! woodland floor, rock, sand, worked earth or snow. Colours are in `palette.rs`; the
//! other numbers that set the look are at the top of each shader. The shaders are built
//! into the program, so nothing here depends on a file being present.
use crate::{
    origin::{Followed, Origin},
    palette,
    sim::Sim,
};
use bevy::{
    asset::embedded_asset,
    math::DVec2,
    mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef, VertexFormat},
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    shader::{ShaderRef, load_shader_library},
};

pub mod land;

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundExtension>;
pub type SeaMaterial = ExtendedMaterial<StandardMaterial, SeaExtension>;
pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;

/// The snow line today: half way up the old rule, by which snow came in from 650 to
/// 820 m, sooner or later by the same broad noise the shader still moves it by.
const SNOW_LINE: f32 = 690.0;
/// Snow lines closer than this, in metres, are drawn as the same one.
const SNOW_STEP: f32 = 0.5;
/// Stands for "everywhere" and "nowhere": beyond any height, noise included.
const OFF_THE_MAP: f32 = 100_000.0;
/// What the same are drawn as in the snow lines for the whole map, which are drawn out
/// between one place and the next and so must not be far beyond any height.
const SNOW_AFAR: (f32, f32) = (-150.0, 4_500.0);
/// How many places each way the snow line is known for over the whole map. Must match
/// `SNOW_PLACES` in `shaders/ground.wesl`.
pub const SNOW_PLACES: usize = 12;
const SNOW_VECTORS: usize = SNOW_PLACES * SNOW_PLACES / 4;
/// Metres from where the camera looks between which the country's own snow lines take over
/// from the camera's. Must match `SNOW_AFAR` in `shaders/ground.wesl`.
const SNOW_AFAR_FROM: (f32, f32) = (20_000.0, 90_000.0);

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The layers of noise the ground is drawn with: how far across the features of each are,
/// in metres, and how far it is turned, in radians, so that no two line up. In the order
/// they are named in `shaders/ground.wesl`; the last, the rills down a bank, must not be
/// turned.
const GROUND_LAYERS: [(f64, f64); 12] = [
    (900.0, 0.4),
    (310.0, 1.3),
    (120.0, 2.2),
    (46.0, 0.9),
    (17.0, 1.9),
    (7.0, 2.9),
    (2.3, 0.6),
    (0.8, 1.6),
    (0.32, 2.5),
    (0.13, 0.1),
    (4.2, 0.2),
    (0.9, 0.0),
];
/// The same for the waves on the sea, the longest first.
const SEA_LAYERS: [(f64, f64); 5] = [(260.0, 0.7), (23.0, 0.3), (8.5, 1.1), (3.1, 2.0), (1.1, 2.7)];

/// What kind of ground a vertex is, carried in the mesh's vertex colour. Whatever
/// follows from height and slope alone is left to the shader.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    /// Lush (0) to dry (1), over kilometres.
    pub dry: f32,
    /// The same as it is drawn from far off: high ground and whole regions are drier.
    pub dry_afar: f32,
    /// Whether the railway has dug here.
    pub dug: bool,
    /// Whether it has tipped here.
    pub filled: bool,
}

impl Weights {
    pub fn packed(self) -> [f32; 4] {
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        [self.dry_afar, self.dry, flag(self.dug), flag(self.filled)]
    }
}

/// What stands on a vertex: the tops of the trees and the share of the ground under them,
/// the open ground and how far it is not meadow, and how tall the trees are with the shares
/// that are fields and fresh cuttings and those too small to be told apart;
/// then the colour of the tops in snow and how far they are evergreen. Colours are carried as
/// their square roots, for the dark ones to be told apart in a byte.
pub const CROWNS: MeshVertexAttribute = MeshVertexAttribute::new("Ground_Crowns", 0x6C6F_6701, VertexFormat::Unorm8x4);
pub const OPEN: MeshVertexAttribute = MeshVertexAttribute::new("Ground_Open", 0x6C6F_6702, VertexFormat::Unorm8x4);
pub const STAND: MeshVertexAttribute = MeshVertexAttribute::new("Ground_Stand", 0x6C6F_6703, VertexFormat::Unorm8x4);
pub const WINTER: MeshVertexAttribute = MeshVertexAttribute::new("Ground_Winter", 0x6C6F_6704, VertexFormat::Unorm8x4);

impl land::Land {
    /// The values of [`CROWNS`], [`OPEN`], [`STAND`] and [`WINTER`].
    pub fn packed(&self) -> [[u8; 4]; 4] {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let tint = |c: Vec3, share: f32| [byte(c.x.max(0.0).sqrt()), byte(c.y.max(0.0).sqrt()), byte(c.z.max(0.0).sqrt()), byte(share)];
        let stand = [self.rough, self.fields, self.slash, self.scattered].map(byte);
        [tint(self.crowns, self.canopy), tint(self.open, self.bare), stand, tint(self.winter, self.evergreen)]
    }
}

/// THE SNOW HOOK. The height in metres above which snow lies; `None` for no snow
/// anywhere. This is the one thing to set to draw snow from the climate: write to it as
/// often as every frame (`climate.snow_line(time, x, z)` where the camera looks fits it
/// as it stands) and [`feed_snow_line`] passes it to the shader, which breaks the line
/// up with noise and lets snow slide off steep ground.
///
/// It is one height for all the ground near by. Country far off, in a view from high up,
/// is drawn with [`SnowAfar`].
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct SnowLine(pub Option<f32>);

impl Default for SnowLine {
    fn default() -> Self {
        Self(Some(SNOW_LINE))
    }
}

/// The heights above which snow lies over the whole map, row by row from its north-west
/// corner to its south-east, for ground too far from the camera for [`SnowLine`] to be true
/// of it.
#[derive(Resource, Clone, PartialEq, Debug)]
pub struct SnowAfar([f32; SNOW_PLACES * SNOW_PLACES]);

impl Default for SnowAfar {
    fn default() -> Self {
        Self([SNOW_LINE; SNOW_PLACES * SNOW_PLACES])
    }
}

impl SnowAfar {
    pub const COUNT: usize = SNOW_PLACES * SNOW_PLACES;

    /// The place on the map that one of the heights is for.
    pub fn place(i: usize) -> DVec2 {
        let share = DVec2::new((i % SNOW_PLACES) as f64, (i / SNOW_PLACES) as f64) / (SNOW_PLACES - 1) as f64;
        (share - 0.5) * 2.0 * logistically_land::WORLD_HALF
    }

    /// Takes note of the snow line at one of the places, if it has moved.
    pub fn note(mut afar: Mut<Self>, i: usize, line: Option<f32>) {
        let line = line.map_or(SNOW_AFAR.1, |line| if line <= 0.0 { SNOW_AFAR.0 } else { line.min(SNOW_AFAR.1) });
        if (afar.0[i] - line).abs() > SNOW_STEP {
            afar.0[i] = line;
        }
    }

    /// The height above which snow lies at a place, for a camera that looks at `eye` and
    /// has `near` for its own snow line: that one near by and the country's own far off,
    /// mixed as the ground's shader mixes them. Nothing here asks the climate anything.
    pub fn line_at(&self, at: DVec2, eye: DVec2, near: SnowLine) -> f32 {
        let far = smoothstep(SNOW_AFAR_FROM.0, SNOW_AFAR_FROM.1, at.distance(eye) as f32);
        if far <= 0.0 {
            return near.height();
        }
        let last = (SNOW_PLACES - 1) as f64;
        let p = ((at / (2.0 * logistically_land::WORLD_HALF) + 0.5).clamp(DVec2::ZERO, DVec2::ONE) * last).as_vec2();
        let cell = p.floor().min(Vec2::splat(last as f32 - 1.0));
        let (f, i) = (p - cell, (cell.x as usize, cell.y as usize));
        let line = |dx: usize, dz: usize| self.0[(i.1 + dz) * SNOW_PLACES + i.0 + dx];
        let north = line(0, 0) + (line(1, 0) - line(0, 0)) * f.x;
        let south = line(0, 1) + (line(1, 1) - line(0, 1)) * f.x;
        let afar = north + (south - north) * f.y;
        near.height() + (afar - near.height()) * far
    }

    fn packed(&self) -> [Vec4; SNOW_VECTORS] {
        std::array::from_fn(|i| Vec4::from_slice(&self.0[i * 4..i * 4 + 4]))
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

/// A layer of noise, as the shaders are given it. Must match `Layer` in
/// `shaders/noise.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Layer {
    /// Where the drawn world's origin falls in it: the part of a cell, then whole cells.
    origin: Vec4,
    /// The cosine and sine of its turn, then the size of its features.
    shape: Vec4,
}

impl Layer {
    /// Worked out here and not in the shader because it takes `f64`: half way across the map
    /// is millions of the finest layer's cells from the middle.
    fn seen_from(origin: Origin, (size, turn): (f64, f64)) -> Layer {
        // The numbers added keep layers from sharing their cells about the middle of the map.
        let cells = DVec2::from_angle(turn).rotate(origin.plan()) / size + turn * 17.0;
        let (whole, part) = (cells.floor(), cells - cells.floor());
        Layer {
            origin: Vec4::new(part.x as f32, part.y as f32, whole.x as f32, whole.y as f32),
            shape: Vec4::new(turn.cos() as f32, turn.sin() as f32, size as f32, 0.0),
        }
    }

    fn all<const N: usize>(origin: Origin, layers: [(f64, f64); N]) -> [Layer; N] {
        layers.map(|layer| Layer::seen_from(origin, layer))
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
    layers: [Layer; GROUND_LAYERS.len()],
    snow_afar: [Vec4; SNOW_VECTORS],
    origin: Vec4,
    snow_line: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct GroundExtension {
    #[uniform(100)]
    look: GroundUniform,
}

impl MaterialExtension for GroundExtension {
    fn vertex_shader() -> ShaderRef {
        "embedded://logistically/shaders/ground.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://logistically/shaders/ground.wesl".into()
    }

    /// The places must match `GroundVertex` in `shaders/ground.wesl`.
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let mut carried = vec![
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(5),
            CROWNS.at_shader_location(8),
            OPEN.at_shader_location(9),
            STAND.at_shader_location(10),
            WINTER.at_shader_location(11),
        ];
        if layout.0.contains(Mesh::ATTRIBUTE_UV_0) {
            carried.push(Mesh::ATTRIBUTE_UV_0.at_shader_location(2));
        }
        descriptor.vertex.buffers = vec![layout.0.get_layout(&carried)?];
        Ok(())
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
    layers: [Layer; SEA_LAYERS.len()],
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

/// Must match `Waters` in `shaders/water.wesl`.
#[derive(Clone, Debug, ShaderType)]
pub struct WaterUniform {
    sky: Vec4,
    haze: Vec4,
    river: Vec4,
    lake: Vec4,
    sand: Vec4,
    shingle: Vec4,
    layers: [Layer; SEA_LAYERS.len()],
    /// January is 0.
    month: u32,
}

/// Rivers and lakes: see `water.rs`.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct WaterExtension {
    #[uniform(100)]
    look: WaterUniform,
}

impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        "embedded://logistically/shaders/water.wesl".into()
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
        embedded_asset!(app, "shaders/water.wesl");
        app.init_resource::<SnowLine>()
            .init_resource::<SnowAfar>()
            .add_plugins((
                MaterialPlugin::<GroundMaterial>::default(),
                MaterialPlugin::<SeaMaterial>::default(),
                MaterialPlugin::<WaterMaterial>::default(),
            ))
            .add_systems(PreUpdate, feed_origin.after(Followed))
            .add_systems(Update, (feed_snow_line, feed_month));
    }
}

/// Tells the shaders where the drawn world's origin has moved to, in the frame it moves, so
/// that the ground and the waves look as they did.
fn feed_origin(
    origin: Res<Origin>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut seas: ResMut<Assets<SeaMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
) {
    if !origin.is_changed() {
        return;
    }
    for (_, material) in grounds.iter_mut() {
        material.extension.look.move_to(*origin);
    }
    for (_, material) in seas.iter_mut() {
        material.extension.look.layers = Layer::all(*origin, SEA_LAYERS);
    }
    for (_, material) in waters.iter_mut() {
        material.extension.look.layers = Layer::all(*origin, SEA_LAYERS);
    }
}

/// Tells the rivers and lakes the month, for those that dry up.
fn feed_month(sim: Res<Sim>, mut told: Local<Option<u32>>, mut waters: ResMut<Assets<WaterMaterial>>) {
    let month = sim.calendar().date(sim.now()).month - 1;
    if told.replace(month) != Some(month) {
        for (_, material) in waters.iter_mut() {
            material.extension.look.month = month;
        }
    }
}

impl GroundUniform {
    fn move_to(&mut self, origin: Origin) {
        self.layers = Layer::all(origin, GROUND_LAYERS);
        let (at, across) = (origin.plan(), 2.0 * logistically_land::WORLD_HALF);
        self.origin = Vec4::new(at.x as f32, at.y as f32, across as f32, 0.0);
    }
}

/// Passes the snow lines on to the ground's material when they have moved.
fn feed_snow_line(line: Res<SnowLine>, afar: Res<SnowAfar>, mut materials: ResMut<Assets<GroundMaterial>>) {
    if afar.is_changed() {
        let packed = afar.packed();
        for (_, material) in materials.iter_mut() {
            material.extension.look.snow_afar = packed;
        }
    }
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
    let mut material = ExtendedMaterial {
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
                layers: Layer::all(Origin::default(), GROUND_LAYERS),
                snow_afar: SnowAfar::default().packed(),
                origin: Vec4::ZERO,
                snow_line: SnowLine::default().height(),
            },
        },
    };
    material.extension.look.move_to(Origin::default());
    material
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
                layers: Layer::all(Origin::default(), SEA_LAYERS),
            },
        },
    }
}

pub fn water_material() -> WaterMaterial {
    let c = |rgb| Vec4::from_array(palette::linear(rgb));
    ExtendedMaterial {
        base: StandardMaterial { alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.25, cull_mode: None, ..default() },
        extension: WaterExtension {
            look: WaterUniform {
                sky: palette::SKY.to_linear().to_vec4(),
                haze: palette::HAZE.to_linear().to_vec4(),
                river: c(palette::RIVER),
                lake: c(palette::LAKE),
                sand: c(palette::SAND),
                shingle: c(palette::SHINGLE),
                layers: Layer::all(Origin::default(), SEA_LAYERS),
                month: 0,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cell a layer has at a place and how far into it the place is, as the shader works
    /// it out.
    fn cell(layer: &Layer, shown: Vec3) -> (DVec2, Vec2) {
        let (c, s, size) = (layer.shape.x, layer.shape.y, layer.shape.z);
        let p = Vec2::new(c * shown.x - s * shown.z, s * shown.x + c * shown.z) / size + layer.origin.xy();
        (p.floor().as_dvec2() + layer.origin.zw().as_dvec2(), p - p.floor())
    }

    #[test]
    fn the_noise_stays_where_it_is_when_the_origin_moves() {
        let place = crate::origin::spot(DVec2::new(430_123.4, -298_765.4), 120.0);
        let near = |east: f64| Origin::at(DVec2::new(430_080.0 + east, -299_008.0));
        for shape in GROUND_LAYERS.into_iter().chain(SEA_LAYERS) {
            let seen = [0.0, 2_048.0].map(|east| {
                let (cell, part) = cell(&Layer::seen_from(near(east), shape), near(east).shown(place));
                cell + part.as_dvec2()
            });
            assert!(seen[0].distance(seen[1]) < 0.02, "a layer of {} m slid by {} cells", shape.0, seen[0].distance(seen[1]));
        }
    }

    #[test]
    fn the_shader_names_every_layer_of_noise() {
        let ground = include_str!("shaders/ground.wesl");
        assert!(ground.contains(&format!("const LAYERS: u32 = {}u;", GROUND_LAYERS.len())));
        assert!(ground.contains(&format!("const RILLS: u32 = {}u;", GROUND_LAYERS.len() - 1)));
        assert!(ground.contains(&format!("const SNOW_PLACES: u32 = {SNOW_PLACES}u;")));
        for shader in [include_str!("shaders/sea.wesl"), include_str!("shaders/water.wesl")] {
            assert!(shader.contains(&format!("array<Layer, {}>", SEA_LAYERS.len())));
        }
        assert_eq!(GROUND_LAYERS[GROUND_LAYERS.len() - 1].1, 0.0);
    }

    #[test]
    fn the_snow_lines_for_the_map_reach_its_corners() {
        let half = logistically_land::WORLD_HALF;
        assert_eq!(SnowAfar::place(0), DVec2::splat(-half));
        assert_eq!(SnowAfar::place(SnowAfar::COUNT - 1), DVec2::splat(half));
        let mut world = World::new();
        world.init_resource::<SnowAfar>();
        SnowAfar::note(world.resource_mut(), 5, Some(0.0));
        SnowAfar::note(world.resource_mut(), 6, None);
        assert_eq!(world.resource::<SnowAfar>().packed()[1].yz(), Vec2::new(SNOW_AFAR.0, SNOW_AFAR.1));
    }

    #[test]
    fn the_snow_line_covers_its_extremes() {
        assert_eq!(SnowLine::default().height(), SNOW_LINE);
        assert_eq!(SnowLine(Some(250.0)).height(), 250.0);
        assert!(SnowLine(Some(0.0)).height() < -10_000.0);
        assert!(SnowLine(None).height() > 10_000.0);
    }
}
