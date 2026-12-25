// The surface of the sea: a clear skin that shows the bed below (which the ground's
// shader has already tinted by its depth) and reflects the sky, more so edge-on.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::globals,
};
import package::shaders::noise::{Layer, layer};

// ---- Numbers to tune -------------------------------------------------------------
// How far waves tip the surface, as a slope, and how fast they move, in metres a second.
const RIPPLE: f32 = 0.055;
const DRIFT: f32 = 1.1;
// How much the water covers what is under it, seen from straight above.
const COVER: f32 = 0.22;
// ----------------------------------------------------------------------------------

// Must match `SeaUniform` in `ground.rs`.
struct Sea {
    sky: vec4<f32>,
    haze: vec4<f32>,
    // Waves from the longest to the shortest: `SEA_LAYERS` in `ground.rs`.
    layers: array<Layer, 5>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> sea: Sea;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let world = in.world_position.xyz;
    let across = length(dpdx(world));
    let along = length(dpdy(world));
    let pixel = max(mix(min(across, along), max(across, along), 0.6), 0.001);

    // Waves of several lengths, each running its own way.
    let t = globals.time * DRIFT;
    let at = world.xz;
    let gusts = layer(at + vec2(t * 2.0, t), sea.layers[0u], pixel).x;
    var tip = layer(at + vec2(t, 0.3 * t), sea.layers[1u], pixel).yz * 0.35;
    tip += layer(at + vec2(-0.4 * t, t), sea.layers[2u], pixel).yz * 0.5;
    tip += layer(at + vec2(0.9 * t, -0.5 * t), sea.layers[3u], pixel).yz * 0.6;
    tip += layer(at + vec2(-0.7 * t, -0.6 * t), sea.layers[4u], pixel).yz * 0.5;
    tip *= RIPPLE * (1.0 + 0.5 * gusts);
    pbr.N = normalize(vec3(-tip.x, 1.0, -tip.y));

    let facing = clamp(dot(pbr.N, pbr.V), 0.0, 1.0);
    let mirror = 0.02 + 0.98 * pow(1.0 - facing, 5.0);
    let reflected = reflect(-pbr.V, pbr.N);
    let sky = mix(sea.haze.rgb, sea.sky.rgb, smoothstep(0.0, 0.5, reflected.y));

    var out: FragmentOutput;
    let lit = apply_pbr_lighting(pbr).rgb * (1.0 + 0.15 * gusts);
    let alpha = clamp(COVER + mirror, 0.0, 1.0);
    let colour = mix(lit, sky, mirror / alpha);
    out.color = main_pass_post_lighting_processing(pbr, vec4(colour, alpha));
    return out;
}
