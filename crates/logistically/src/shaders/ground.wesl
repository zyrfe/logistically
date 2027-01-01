// The surface of the ground. What kind of ground a point is comes from the weights the
// mesh carries (see `Weights` in `ground.rs` and `Land` in `ground/land.rs`), its height and its slope at this very
// pixel; what that kind looks like is made here from noise.
//
// The colours are in `palette.rs`. Every other number that sets the look is a constant
// in the block below. Lengths are metres, `steep` is one less the upward part of the
// ground's normal (0.10 is a slope of 26 degrees, 0.29 one of 45).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};
import package::shaders::noise::{Layer, beds, hash, layer, shown};

// ---- Numbers to tune -------------------------------------------------------------

// How many pixels wide a surface seen edge-on may smear before detail is given up: 0
// keeps detail as if seen square on, 1 gives it up by the longer side of the pixel.
const EDGE_ON: f32 = 0.5;

// Grass: how far each scale of blotch shifts it between lush and straw.
const GRASS_BROAD: f32 = 0.16;
const GRASS_FIELD: f32 = 0.22;
const GRASS_PATCH: f32 = 0.24;
const GRASS_TUFT: f32 = 0.22;
// How rough tufts make it, as a slope, and how much they lighten and darken it.
const TUFT_RELIEF: f32 = 0.30;
const TUFT_SHADE: f32 = 0.42;

// Rock shows where it is steeper than this, give or take the raggedness.
const ROCK_STEEP: f32 = 0.125;
const ROCK_EDGE: f32 = 0.012;
const ROCK_RAGGED: f32 = 0.055;
// Turf thins to stony soil from here up to the rock.
const THIN_STEEP: f32 = 0.055;
// Beds of rock: how thick, and how far they wander from level.
const BED_MASSIVE: f32 = 27.0;
const BED_THICK: f32 = 8.5;
const BED_MIDDLE: f32 = 2.6;
const BED_THIN: f32 = 0.75;
const BED_WANDER: f32 = 14.0;
const BED_RELIEF: f32 = 0.8;
const JOINT_DARK: f32 = 0.32;

// Woods: the floor under trees gives way to the look of their tops between these
// distances from the eye, since the trees themselves are only drawn near by.
const CANOPY_FROM: f32 = 1500.0;
const CANOPY_FULL: f32 = 4000.0;
const CANOPY_RELIEF: f32 = 0.55;
// How far the tops are lightened and darkened by crowns and stands: for the lowest trees,
// and how much more for the tallest; and how dark the gaps between crowns are.
const CANOPY_SHADE: f32 = 0.40;
const CANOPY_ROUGH: f32 = 0.50;
const CANOPY_GAPS: f32 = 0.22;
// How much of the snow lying under trees their tops hide, seen from too far for the trees:
// leafless ones, and evergreens. And how much more ground than their own they hide, standing
// up as they do, as a power of the share that is open.
const CANOPY_HIDES: vec2<f32> = vec2(0.84, 0.98);
const CANOPY_LEANS: f32 = 2.5;
// Trees standing apart are drawn as dots while a stand this many metres wide can be made
// out; past that the ground takes their share of its colour.
const STANDS_APART: f32 = 46.0;
// Where fields are too small to be told apart they are scattered through the forest, as
// many as there are: how sharp their edges are, and how widely the noise they are cut from
// is spread.
const FIELD_EDGE: f32 = 0.07;
const FIELD_SPREAD: f32 = 0.13;
// How many metres of them must be made out for that, before their share is laid evenly.
const FIELDS_APART: f32 = 200.0;
// The trees left standing in farmland. Must match `RegrowthRules::lone`.
const LONE: f32 = 0.02;
// Farmland: how far one field goes from another toward pasture or stubble, for each part of
// its colour, how much lighter or darker it may be, and how dark the hedges between are and
// half how wide, in metres.
const FIELD_CROP: vec3<f32> = vec3(-0.16, -0.05, -0.11);
const FIELD_SHADE: f32 = 0.08;
const HEDGE_SHADE: f32 = 0.24;
const HEDGE: f32 = 2.5;
// The litter of a cutting.
const SLASH_SHADE: f32 = 0.75;

// Seen from far off, real slopes and the drift of the grass from lush to dry are too faint
// to tell plains from hills. Between these distances from the eye slopes come to be shaded
// this many times as steep, and the dryness to be that of the country at large.
const FROM_AFAR: vec2<f32> = vec2(60000.0, 260000.0);
const STOOD_UP: f32 = 3.0;

// The shore, by height above the sea and by distance from it.
const SAND_TO: f32 = 2.1;
const SHINGLE_AT: f32 = 0.75;
const WET_REACH: f32 = 7.0;
const SWASH: f32 = 2.2;
const FOAM_WIDTH: f32 = 1.1;
// The depth over which the sea hides about two thirds of its bed.
const MURK: f32 = 1.3;

// Banks of rivers and shores of lakes, by height above the water: wet mud and shingle to the
// first, bare stones and sand thinning out into the turf by the second. The last must match
// `FAR_FROM_WATER` in `terrain_view.rs`.
const BANK_WET: f32 = 0.12;
const BANK_BARE: f32 = 0.75;
const FAR_FROM_WATER: f32 = 3.0;

// Snow: the metres of height over which it thickens either side of the snow line, how
// far broad and fine noise move the line, and the slopes it slides off.
const SNOW_SOFT: f32 = 14.0;
const SNOW_BROAD: f32 = 90.0;
const SNOW_FINE: f32 = 30.0;
const SNOW_SLIDES: vec2<f32> = vec2(0.24, 0.36);
// Between these distances from the eye, in metres, the snow line comes to be the one for
// the country there and not the one for where the camera looks.
const SNOW_AFAR: vec2<f32> = vec2(20000.0, 90000.0);

// ----------------------------------------------------------------------------------

// The layers of noise, by name: their sizes and turns are `GROUND_LAYERS` in `ground.rs`,
// in this order.
const N900: u32 = 0u;
const N310: u32 = 1u;
const N120: u32 = 2u;
const N46: u32 = 3u;
const N17: u32 = 4u;
const N7: u32 = 5u;
const N2: u32 = 6u;
const N08: u32 = 7u;
const N03: u32 = 8u;
const N01: u32 = 9u;
const CRACKS: u32 = 10u;
const RILLS: u32 = 11u;
const LAYERS: u32 = 12u;

// Snow lines are given for this many places each way across the map, four to a vector.
const SNOW_PLACES: u32 = 12u;

// Must match `GroundUniform` in `ground.rs`.
struct Ground {
    lush: vec4<f32>,
    grass: vec4<f32>,
    olive: vec4<f32>,
    straw: vec4<f32>,
    soil: vec4<f32>,
    litter: vec4<f32>,
    rock: vec4<f32>,
    rock_dark: vec4<f32>,
    rock_pale: vec4<f32>,
    sand: vec4<f32>,
    shingle: vec4<f32>,
    seabed: vec4<f32>,
    deep: vec4<f32>,
    earth: vec4<f32>,
    earth_dark: vec4<f32>,
    earth_pale: vec4<f32>,
    snow: vec4<f32>,
    layers: array<Layer, LAYERS>,
    // Heights above which snow lies, over the whole map, row by row from its north-west.
    snow_afar: array<vec4<f32>, SNOW_PLACES * SNOW_PLACES / 4u>,
    // Where the drawn world's origin is on the map (xy), and the width of the map (z).
    origin: vec4<f32>,
    // Height above which snow lies where the camera looks.
    snow_line: f32,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ground: Ground;

// The height above which snow lies at a place given for the map as a whole.
fn snow_place(x: u32, z: u32) -> f32 {
    let i = z * SNOW_PLACES + x;
    return ground.snow_afar[i / 4u][i % 4u];
}

// The height above which snow lies: near by, the one for where the camera looks; far off,
// the one for the country there.
fn snow_line(at: vec2<f32>, away: f32) -> f32 {
    let far = smoothstep(SNOW_AFAR.x, SNOW_AFAR.y, away);
    if far <= 0.0 {
        return ground.snow_line;
    }
    let last = f32(SNOW_PLACES - 1u);
    let p = clamp((at + ground.origin.xy) / ground.origin.z + 0.5, vec2(0.0), vec2(1.0)) * last;
    let cell = min(floor(p), vec2(last - 1.0));
    let f = p - cell;
    let i = vec2<u32>(cell);
    let north = mix(snow_place(i.x, i.y), snow_place(i.x + 1u, i.y), f.x);
    let south = mix(snow_place(i.x, i.y + 1u), snow_place(i.x + 1u, i.y + 1u), f.x);
    return mix(ground.snow_line, mix(north, south, f.y), far);
}

// What `ground.rs` asks for of a mesh, in `GroundExtension::specialize`.
struct GroundVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @location(5) color: vec4<f32>,
    @location(8) crowns: vec4<f32>,
    @location(9) open: vec4<f32>,
    @location(10) stand: vec4<f32>,
    @location(11) winter: vec4<f32>,
};

struct GroundPoint {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    // How dry it is here (g), and in the country at large (r); dug (b) and tipped (a).
    @location(5) color: vec4<f32>,
    // The tops of the trees, as the root of their colour, and the share of ground under them.
    @location(8) crowns: vec4<f32>,
    // The same for open ground that is not meadow.
    @location(9) open: vec4<f32>,
    // How tall the trees are (r), farmland (g), fresh cuttings (b), and the share of all the
    // ground that is in fields too small to be told apart (a).
    @location(10) stand: vec4<f32>,
    // The tops where snow lies, as the root of their colour, and the share of them in leaf.
    @location(11) winter: vec4<f32>,
};

// The fields of farmland, laid in rows like bricks in a wall, each row shifted its own way:
// two numbers in -1 to 1 for the field a place is in, and how near its hedge the place is.
fn field(at: vec2<f32>, l: Layer, pixel: f32) -> vec3<f32> {
    let size = l.shape.z;
    let strength = shown(size, pixel);
    if strength <= 0.0 {
        return vec3(0.0);
    }
    let c = l.shape.x;
    let s = l.shape.y;
    var p = vec2(c * at.x - s * at.y, s * at.x + c * at.y) / size + l.origin.xy;
    let first = vec2<i32>(l.origin.zw);
    p.x += 0.5 * hash(vec2(i32(floor(p.y)) + first.y, 7919));
    var cell = vec2<i32>(floor(p)) + first;
    var f = fract(p);
    // Some take up two places in their row.
    let odd = cell.x & 1;
    if hash(vec2(cell.x - odd, cell.y + 1543)) > -0.1 {
        cell.x -= odd;
        f.x = select(min(f.x, 0.5), max(f.x, 0.5), odd == 1);
    }
    let edge = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y)) * size;
    let hedge = (1.0 - smoothstep(HEDGE, HEDGE + 1.5 + pixel, edge)) * min(2.0 * HEDGE / pixel, 1.0);
    return strength * vec3(hash(cell), hash(cell + vec2(0, 4099)), hedge);
}

@vertex
fn vertex(in: GroundVertex) -> GroundPoint {
    var out: GroundPoint;
    let place = mesh_functions::get_world_from_local(in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(place, vec4(in.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(in.normal, in.instance_index);
@if(VERTEX_UVS_A)
    out.uv = in.uv;
    out.color = in.color;
    out.crowns = in.crowns;
    out.open = in.open;
    out.stand = in.stand;
    out.winter = in.winter;
    return out;
}

@fragment
fn fragment(in: GroundPoint, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var seen: VertexOutput;
    seen.position = in.position;
    seen.world_position = in.world_position;
    seen.world_normal = in.world_normal;
@if(VERTEX_UVS_A)
    seen.uv = in.uv;
@if(VERTEX_COLORS)
    seen.color = in.color;
    var pbr = pbr_input_from_standard_material(seen, is_front);
    let world = in.world_position.xyz;
    let at = world.xz;
    let height = world.y;
    let away = distance(world, view.world_position.xyz);

    // How much ground this pixel covers.
    let across = length(dpdx(world));
    let along = length(dpdy(world));
    let small = min(across, along);
    let pixel = max(mix(small, max(across, along), EDGE_ON), 0.001);
    let pixel_up = max(max(abs(dpdx(height)), abs(dpdy(height))), 0.001);

    let afar = smoothstep(FROM_AFAR.x, FROM_AFAR.y, away);
    let stood = 1.0 + (STOOD_UP - 1.0) * afar;
    let up = normalize(normalize(in.world_normal) * vec3(stood, 1.0, stood));
    let steep = 1.0 - up.y;
    let slope = length(up.xz) / max(up.y, 0.05);

    let weights = in.color;
    let dryness = mix(weights.g, weights.r, afar);

    // Noise from the scale of a valley down to that of a tuft, used by every ground.
    let n900 = layer(at, ground.layers[N900], pixel);
    let n310 = layer(at, ground.layers[N310], pixel);
    let n120 = layer(at + n310.yz * 25.0, ground.layers[N120], pixel);
    let n46 = layer(at + n120.yz * 9.0, ground.layers[N46], pixel);
    let n17 = layer(at + n46.yz * 4.0, ground.layers[N17], pixel);
    let n7 = layer(at, ground.layers[N7], pixel);
    let n2 = layer(at, ground.layers[N2], pixel);
    let n08 = layer(at, ground.layers[N08], pixel);
    let n03 = layer(at, ground.layers[N03], pixel);
    let n01 = layer(at, ground.layers[N01], pixel);
    let ragged = n46.x * 0.3 + n17.x * 0.35 + n7.x * 0.25 + n2.x * 0.2 + n08.x * 0.1;
    let grain = n2.x * 0.3 + n08.x * 0.35 + n03.x * 0.4 + n01.x * 0.4;

    // Grass, from lush through olive to straw.
    let dry = dryness + (n900.x * 0.6 + n310.x * 0.5) * GRASS_BROAD
        + (n120.x * 0.6 + n46.x * 0.55) * GRASS_FIELD
        + (n17.x * 0.55 + n7.x * 0.5) * GRASS_PATCH
        + (n2.x * 0.5 + n08.x * 0.5) * GRASS_TUFT;
    var colour = mix(ground.lush.rgb, ground.grass.rgb, smoothstep(0.22, 0.44, dry));
    colour = mix(colour, ground.olive.rgb, smoothstep(0.46, 0.60, dry));
    colour = mix(colour, ground.straw.rgb, 0.85 * smoothstep(0.62, 0.95, dry));
    // Dead stalks among the green, and bare places among the dead.
    colour = mix(colour, ground.straw.rgb, 0.32 * smoothstep(0.25, 0.75, n03.x * 0.7 + n08.x * 0.6 + dry - 0.45));
    colour = mix(colour, ground.soil.rgb, 0.55 * smoothstep(0.30, 0.60, ragged - 0.28 + (dry - 0.5) * 0.5));
    colour *= max(1.0 + grain * TUFT_SHADE, 0.6);
    var relief = (n2.yz * 0.45 + n08.yz * 0.4 + n03.yz * 0.4 + n01.yz * 0.4) * TUFT_RELIEF + n7.yz * 0.05;
    var roughness = 0.95;

    // Ground that is not meadow: grassland, scrub and desert, farmland, a fresh cutting.
    if in.open.a > 0.0 {
        let litter = n7.x * 0.45 + n2.x * 0.45 + n17.x * 0.35;
        let tone = 1.0 - (dry - dryness) * 0.55 + grain * TUFT_SHADE
            + litter * SLASH_SHADE * in.stand.b;
        var laid = in.open.rgb * in.open.rgb * max(tone, 0.4);
        if in.stand.g > 0.0 {
            let lot = field(at, ground.layers[N120], pixel);
            laid *= 1.0 + in.stand.g * (lot.x * FIELD_CROP + lot.y * FIELD_SHADE - lot.z * HEDGE_SHADE);
        }
        colour = mix(colour, laid, in.open.a);
    }

    // The share of the ground under trees. Fields are cut out of the forest where they are.
    var canopy = in.crowns.a;
    let farmed = in.stand.a;
    if farmed > 0.004 && farmed < 0.996 {
        let odds = log((1.0 - farmed) / farmed) * FIELD_SPREAD;
        let there = smoothstep(-FIELD_EDGE, FIELD_EDGE, n310.x * 0.75 + n120.x * 0.45 - odds);
        let fields = mix(farmed, there, shown(FIELDS_APART, pixel));
        canopy *= (1.0 - (1.0 - LONE) * fields) / (1.0 - (1.0 - LONE) * farmed);
    }

    // Woods. Near by, their share of the ground is cut to a ragged edge or to single trees.
    let cut_out = smoothstep(0.30, 0.62, canopy + ragged * 0.35 + n120.x * 0.22 + n310.x * 0.15);
    let wooded = mix(min(canopy, 1.0), cut_out, shown(STANDS_APART, pixel));
    let tops = smoothstep(CANOPY_FROM, CANOPY_FULL, away);
    var canopy_tone = vec3(1.0);
    if wooded > 0.0 {
        let tint = in.crowns.rgb * in.crowns.rgb;
        let mossy = smoothstep(-0.35, 0.25, n17.x * 0.3 + n7.x * 0.45 + n2.x * 0.4 + n120.x * 0.2 + 0.12);
        var floor_colour = mix(ground.litter.rgb, tint * 1.1, mossy * 0.75);
        floor_colour *= 1.0 + grain * 0.5;
        // Crowns, clumps of them, and stands of one kind among another.
        let rough = CANOPY_SHADE + CANOPY_ROUGH * in.stand.r;
        let clumps = n46.x * 0.40 + n17.x * 0.45 + n7.x * 0.35 + n120.x * 0.25;
        let gaps = smoothstep(0.05, 0.55, -clumps);
        let stands = n310.x * 0.5 + n120.x * 0.4 + n900.x * 0.3;
        canopy_tone = (1.0 + clumps * rough - gaps * CANOPY_GAPS) * (1.0 + stands * vec3(0.24, 0.16, 0.06));
        colour = mix(colour, mix(floor_colour, tint * canopy_tone, tops), wooded);
        let bumps = (n46.yz + n17.yz + n7.yz * 0.6) * 0.25 * CANOPY_RELIEF * (0.7 + in.stand.r);
        relief = mix(relief, mix(relief * 0.6, bumps, tops), wooded);
    }

    // Stony soil where the turf thins, then rock.
    let thin = smoothstep(THIN_STEEP, ROCK_STEEP, steep + ragged * 0.05);
    let stones = ground.soil.rgb * (0.95 + grain * 0.7 + n7.x * 0.15);
    colour = mix(colour, stones, 0.6 * thin * smoothstep(-0.25, 0.35, ragged + n2.x * 0.3 + thin * 0.3));

    // Earth the railway has dug (b) or tipped (a). The marks are on a 2 m grid, so the
    // edge is worn ragged rather than drawn as steps.
    let worked = weights.b + weights.a;
    let bare = smoothstep(0.42, 0.62, worked + (n17.x * 0.35 + n7.x * 0.5 + n2.x * 0.5 + n08.x * 0.35) * 0.5 * smoothstep(0.0, 0.2, worked));
    let dug = weights.b / max(worked, 0.001);

    // Rock is only bared by nature or by digging: a bank is steep but never rock.
    let ledges = beds(height + n46.x * 2.0, BED_MIDDLE, 7, pixel_up);
    let bared = steep + (ragged + ledges.x * 0.25) * ROCK_RAGGED + bare * dug * 0.015;
    let rocky = smoothstep(ROCK_STEEP - ROCK_EDGE, ROCK_STEEP + ROCK_EDGE, bared) * (1.0 - bare * (1.0 - dug));
    var stone_relief = vec2(0.0);
    var stone_tilt = 0.0;
    var stone = vec3(0.0);
    if rocky > 0.0 {
        let level = height + (n310.x * 0.8 + n120.x * 0.5 + n46.x * 0.18) * BED_WANDER + n7.x * 0.25;
        let massive = beds(level, BED_MASSIVE, 4, pixel_up);
        let thick = beds(level + massive.x, BED_THICK, 1, pixel_up);
        let middle = beds(level + thick.x * 1.2, BED_MIDDLE, 2, pixel_up);
        let fine = beds(level + middle.x * 0.3, BED_THIN, 3, pixel_up);
        // Some stretches are plainly bedded and some nearly solid, and stains run
        // across the beds.
        let banded = clamp(0.65 + n120.x * 0.7 + n17.x * 0.4, 0.15, 1.0);
        let tone = (massive.x * 0.38 + thick.x * 0.42 + middle.x * 0.42 + fine.x * 0.34) * banded
            + n46.x * 0.25 + n17.x * 0.22 + n7.x * 0.16;
        stone = mix(ground.rock.rgb, ground.rock_dark.rgb, smoothstep(0.0, 1.0, tone));
        stone = mix(stone, ground.rock_pale.rgb, smoothstep(0.0, 1.0, -tone));
        // Joints: upright cracks, so they depend on where, not how high.
        let wide = 1.0 - smoothstep(0.0, 0.10, abs(n17.x + n2.x * 0.12));
        let narrow = 1.0 - smoothstep(0.0, 0.14, abs(layer(at, ground.layers[CRACKS], pixel).x + n08.x * 0.1));
        let joints = max(wide * shown(17.0 * 0.1, pixel), 0.7 * narrow * shown(4.2 * 0.14, pixel));
        stone *= (1.0 - joints * JOINT_DARK) * (1.0 + n7.x * 0.14 + grain * 0.28);
        // Each bed stands a little proud of or back from the next.
        stone_tilt = clamp(-(massive.y * 0.06 + thick.y * 0.10 + middle.y * 0.16 + fine.y * 0.14) * BED_RELIEF, -0.55, 0.55);
        stone_relief = n17.yz * 0.10 + n7.yz * 0.13 + n2.yz * 0.14 + n08.yz * 0.10;
    }

    if bare > 0.0 {
        // Barrow runs and rills down the batters, trodden grey on the level.
        var soil = mix(ground.earth.rgb, ground.earth_dark.rgb, smoothstep(-0.1, 0.6, n7.x * 0.5 + n2.x * 0.5 + dug * 0.15));
        soil = mix(soil, ground.earth_pale.rgb, smoothstep(0.0, 0.7, n17.x * 0.6 - n2.x * 0.5 + n08.x * 0.3 + (1.0 - dug) * 0.1));
        let fall = up.xz / max(length(up.xz), 0.001);
        // Rills run down the slope whichever way it faces: worked out for slopes that face
        // each way of the map and mixed, since a place on the map cannot be turned with
        // the ground without its pattern sliding.
        let rills = ground.layers[RILLS];
        let down = vec2(height * 0.25) + n7.xx * 0.3;
        let across_x = layer(vec2(at.x + n7.x * 0.3, down.x), Layer(vec4(rills.origin.x, 0.0, rills.origin.z, 0.0), rills.shape), pixel).x;
        let across_z = layer(vec2(at.y + n7.x * 0.3, down.y), Layer(vec4(rills.origin.y, 0.0, rills.origin.w, 0.0), rills.shape), pixel).x;
        let rill = across_x * abs(fall.y) + across_z * abs(fall.x);
        soil *= 1.0 + grain * 0.45 + rill * 0.16 * smoothstep(0.04, 0.12, steep);
        let level = 1.0 - smoothstep(0.004, 0.03, steep);
        soil = mix(soil, ground.shingle.rgb * (0.85 + grain * 0.5), level * 0.45);
        // Weeds take hold in a few places.
        soil = mix(soil, ground.olive.rgb * (0.9 + grain * 0.4), 0.7 * smoothstep(0.34, 0.55, n7.x * 0.45 + n2.x * 0.4 + n08.x * 0.25));
        colour = mix(colour, soil, bare);
        relief = mix(relief, (n2.yz * 0.5 + n08.yz * 0.5 + n03.yz * 0.3) * 0.28, bare);
    }

    // The shore. `beach` is how far inland the point is, by its height and slope.
    let beach = height / max(slope, 0.012);
    let sandy = 1.0 - smoothstep(SAND_TO - 0.5, SAND_TO + 0.5, height + n46.x * 0.5 + n17.x * 0.35 + n7.x * 0.25 + n2.x * 0.15);
    if sandy > 0.0 {
        var shore = ground.sand.rgb * (1.0 + n17.x * 0.06 + n2.x * 0.05 + n08.x * 0.05 + n03.x * 0.09);
        let pebbles = 1.0 - smoothstep(0.10, 0.45, abs(height - SHINGLE_AT + n46.x * 0.25 + n17.x * 0.2) - n2.x * 0.12);
        shore = mix(shore, ground.shingle.rgb * (1.0 + n03.x * 0.7 + n08.x * 0.35), pebbles * 0.75);
        // Marram and dune grass come in before the turf does.
        shore = mix(shore, ground.straw.rgb * (0.9 + grain * 0.5), 0.8 * smoothstep(0.15, 0.4, n7.x * 0.4 + n2.x * 0.4 + (height - SAND_TO + 0.6) * 0.5));
        colour = mix(colour, shore, sandy);
        relief = mix(relief, n08.yz * 0.03 + n03.yz * (0.03 + pebbles * 0.16) + n2.yz * 0.03, sandy);
    }

@if(VERTEX_UVS_A) {
    let over = in.uv.x;
    let stony = (1.0 - smoothstep(BANK_BARE * 0.35, BANK_BARE, over + n7.x * 0.35 + n2.x * 0.25 + n08.x * 0.12))
        * step(over, FAR_FROM_WATER * 0.99);
    if stony > 0.0 {
        var bank = mix(ground.sand.rgb * 0.8, ground.shingle.rgb, smoothstep(-0.3, 0.3, n17.x * 0.5 + n2.x * 0.5));
        bank *= 1.0 + n03.x * 0.55 + n08.x * 0.3;
        let damp = 1.0 - smoothstep(BANK_WET * 0.3, BANK_WET * 1.6, over + n2.x * 0.05);
        bank *= 1.0 - 0.45 * damp;
        colour = mix(colour, bank, stony);
        relief = mix(relief, n03.yz * 0.17 + n08.yz * 0.08, stony);
        roughness = mix(roughness, 0.6, damp * stony);
    }
}

    if rocky > 0.0 {
        // Rubble and turf lodge where the rock is less steep.
        let lodged = smoothstep(0.10, 0.34, ragged + ledges.x * 0.22 + (0.17 - steep) * 1.6) * (1.0 - bare);
        stone = mix(stone, mix(stones, ground.olive.rgb * (0.85 + grain * 0.4), smoothstep(-0.1, 0.3, n7.x + n2.x * 0.5)), lodged * 0.8);
        colour = mix(colour, stone, rocky);
    }
    relief = mix(relief, stone_relief, rocky);
    var tilt = stone_tilt * rocky;

    // Snow. To drive it from the climate, set `SnowLine` (`ground.rs`).
    let lies = smoothstep(
        -SNOW_SOFT,
        SNOW_SOFT,
        height - snow_line(at, away) + (dryness - 0.5) * SNOW_BROAD + ragged * SNOW_FINE,
    );
    let snowy = lies * (1.0 - smoothstep(SNOW_SLIDES.x, SNOW_SLIDES.y, steep + ragged * 0.06 + ledges.x * 0.03));
    if snowy > 0.0 {
        // The tops of the trees stand above it.
        let above = tops * mix(CANOPY_HIDES.x, CANOPY_HIDES.y, in.winter.a) * (1.0 - pow(1.0 - wooded, CANOPY_LEANS));
        let winter = in.winter.rgb * in.winter.rgb * canopy_tone;
        colour = mix(colour, mix(ground.snow.rgb * (1.0 + n7.x * 0.02), winter, above), snowy);
        relief = mix(relief, n7.yz * 0.05 + n2.yz * 0.04, snowy * (1.0 - above));
        tilt *= 1.0 - snowy;
        roughness = mix(roughness, 0.7, snowy);
    }

    // The water's edge: foam where the last wave ran to, wet sand behind it.
    let swash = SWASH * (0.5 + 0.5 * sin(globals.time * 0.7 + n46.x * 5.0 + n17.x * 2.0)) + n7.x * 0.8 + n2.x * 0.3;
    if height < 4.0 {
        let wet = 1.0 - smoothstep(WET_REACH * 0.55, WET_REACH, beach + n7.x * 1.5 - swash * 0.3);
        colour *= 1.0 - 0.42 * wet;
        roughness = mix(roughness, 0.45, wet);
        relief *= 1.0 - 0.7 * wet;
        let line = 1.0 - smoothstep(0.0, FOAM_WIDTH, abs(beach - swash) - n08.x * 0.35);
        let lace = smoothstep(-0.35, 0.35, n08.x * 0.6 + n03.x * 0.5 + 0.1);
        colour = mix(colour, ground.snow.rgb, line * lace * 0.85 * shown(FOAM_WIDTH * 2.0, small));
    }
    // Under the sea the bed takes on the water's own colour with depth. The sea's plane
    // above it only adds the shine, so shallows are light without knowing the depth.
    if height < 0.0 {
        let bed = mix(colour, ground.seabed.rgb * (1.0 + n17.x * 0.2 + n46.x * 0.2), smoothstep(0.3, 3.0, -height));
        colour = mix(ground.deep.rgb, bed * vec3(0.55, 0.92, 0.86), exp(height / MURK));
    }

    // Bend the normal: across the ground by the relief, and up or down by the ledges.
    let ledge = vec3(0.0, 1.0, 0.0) - up * up.y;
    var bent = normalize(up - vec3(relief.x, 0.0, relief.y) + ledge * tilt);
    // Nothing that can be seen faces away: a normal bent past edge-on would come out black.
    let least = min(0.15, dot(up, pbr.V));
    bent = normalize(bent + pbr.V * max(least - dot(bent, pbr.V), 0.0));
    pbr.N = bent;
    pbr.material.base_color = vec4(max(colour, vec3(0.0)), 1.0);
    pbr.material.perceptual_roughness = roughness;

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
