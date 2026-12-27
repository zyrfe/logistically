// The water of rivers and lakes, or the bed where it has dried up: see `water.rs` for the
// sheets it is drawn on. What the mesh carries: how far across the river a point is (-1 to 1)
// and metres down it, as its texture place; the way the river flows, or straight up for a
// lake, as its normal; and as its colour how strongly it shows, the months there is water in
// it (a bit for each, January the lowest), half its width in metres, and whether its bed is
// drawn in the other months (1) or nothing (0).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
};
import package::shaders::noise::{Layer, layer, shown, smooth_noise};

// ---- Numbers to tune -------------------------------------------------------------
// How far waves tip the surface of a lake and a river, as a slope.
const LAKE_RIPPLE: f32 = 0.035;
const RIVER_RIPPLE: f32 = 0.075;
// How fast a river's ripples run down it, in metres a second, and how long and wide they are.
const RUNS: f32 = 1.3;
const LONG: vec2<f32> = vec2(17.0, 5.0);
const WIDE: vec2<f32> = vec2(4.5, 1.6);
// How much the water covers what is under it: at a river's edge, in its middle, and a lake.
const EDGE: f32 = 0.45;
const MIDDLE: f32 = 0.86;
const LAKE: f32 = 0.88;
// How much of a dry bed is sand and not the ground's own grass.
const BED: f32 = 0.92;
// ----------------------------------------------------------------------------------

// Must match `WaterUniform` in `ground.rs`.
struct Waters {
    sky: vec4<f32>,
    haze: vec4<f32>,
    river: vec4<f32>,
    lake: vec4<f32>,
    sand: vec4<f32>,
    shingle: vec4<f32>,
    layers: array<Layer, 5>,
    // The month, January being 0.
    month: u32,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> waters: Waters;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let world = in.world_position.xyz;
    let wide = length(dpdx(world));
    let deep = length(dpdy(world));
    let pixel = max(mix(min(wide, deep), max(wide, deep), 0.6), 0.001);
    let strength = in.color.r;
    let months = u32(round(in.color.g));
    let is_lake = in.world_normal.y > 0.5;
    let wet = ((months >> waters.month) & 1u) == 1u;
    let t = globals.time;
    let at = world.xz;
    // Shallower toward the banks, where the river is as wide as it is drawn.
    let shallow = smoothstep(0.55, 1.0, abs(in.uv.x));

    var out: FragmentOutput;
    if !wet && in.color.a < 0.5 {
        discard;
    }
    if !wet {
        let grit = layer(at, waters.layers[2u], pixel).x * 0.5 + layer(at, waters.layers[4u], pixel).x * 0.5;
        let ragged = layer(at, waters.layers[3u], pixel).x * 0.25;
        pbr.material.base_color = vec4(mix(waters.sand.rgb, waters.shingle.rgb, clamp(0.45 + 0.6 * grit, 0.0, 1.0)), 1.0);
        pbr.material.perceptual_roughness = 0.95;
        pbr.N = vec3(0.0, 1.0, 0.0);
        pbr.world_normal = pbr.N;
        let cover = BED * (1.0 - smoothstep(0.6, 1.0, abs(in.uv.x) + ragged)) * strength;
        let lit = apply_pbr_lighting(pbr).rgb;
        out.color = main_pass_post_lighting_processing(pbr, vec4(lit, cover));
        return out;
    }

    var tip = vec2(0.0);
    var streak = 0.0;
    if is_lake {
        tip = layer(at + vec2(0.5 * t, 0.2 * t), waters.layers[1u], pixel).yz * 0.4;
        tip += layer(at + vec2(-0.3 * t, 0.6 * t), waters.layers[2u], pixel).yz * 0.6;
        tip += layer(at + vec2(0.5 * t, -0.4 * t), waters.layers[3u], pixel).yz * 0.6;
        tip *= LAKE_RIPPLE;
    } else {
        let flow = normalize(in.world_normal.xz);
        let place = vec2(in.uv.y, in.uv.x * in.color.b);
        for (var i = 0u; i < 2u; i++) {
            let size = vec2(LONG[i], WIDE[i]);
            let moved = (place - vec2(t * RUNS * (1.0 + 0.4 * f32(i)), 0.0)) / size;
            let n = smooth_noise(moved, vec2<i32>(0, i32(i) * 977)) * shown(size.y, pixel);
            // Down the river and across it, turned to lie as the river does.
            tip += flow * n.y * size.y / size.x + vec2(-flow.y, flow.x) * n.z;
            streak += 0.5 * n.x;
        }
        tip *= RIVER_RIPPLE;
    }
    pbr.N = normalize(vec3(-tip.x, 1.0, -tip.y));
    pbr.world_normal = vec3(0.0, 1.0, 0.0);
    let body = select(waters.river.rgb * (1.0 + 0.16 * streak), waters.lake.rgb, is_lake);
    pbr.material.base_color = vec4(mix(body, waters.shingle.rgb, select(0.25 * shallow, 0.0, is_lake)), 1.0);

    let facing = clamp(dot(pbr.N, pbr.V), 0.0, 1.0);
    let mirror = 0.02 + 0.98 * pow(1.0 - facing, 5.0);
    let reflected = reflect(-pbr.V, pbr.N);
    let sky = mix(waters.haze.rgb, waters.sky.rgb, smoothstep(0.0, 0.5, reflected.y));
    let cover = select(mix(MIDDLE, EDGE, shallow), LAKE, is_lake);
    let alpha = clamp(cover + mirror, 0.0, 1.0);
    let colour = mix(apply_pbr_lighting(pbr).rgb, sky, mirror / alpha);
    out.color = main_pass_post_lighting_processing(pbr, vec4(colour, alpha * strength));
    return out;
}
