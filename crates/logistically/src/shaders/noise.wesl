// Noise for the ground and the sea. Everything is worked out from the place on the map,
// so there is no texture to repeat, and every layer fades to its own average before it
// becomes finer than a pixel can show, so nothing shimmers when the camera moves.
//
// Positions reach the shader measured from the drawn world's origin, which moves with the
// camera (`origin.rs`). Each layer is told how many of its own cells lie between the middle
// of the map and that origin, so its pattern stays where it is on the map.

// Must match `Layer` in `ground.rs`.
struct Layer {
    // Where the origin falls in the layer: the part of a cell (xy) and whole cells (zw).
    origin: vec4<f32>,
    // How it is turned (the cosine and sine, xy) and how far across its features are, in
    // metres (z).
    shape: vec4<f32>,
};

// A layer is gone when its features are SPAN_NONE pixels across and whole at SPAN_FULL.
const SPAN_NONE: f32 = 1.6;
const SPAN_FULL: f32 = 3.6;

fn scramble(p: vec2<i32>) -> u32 {
    var h = (bitcast<u32>(p.x) * 0x8da6b343u) ^ (bitcast<u32>(p.y) * 0xd8163841u);
    h = (h ^ (h >> 13u)) * 0x5bd1e995u;
    h = (h ^ (h >> 15u)) * 0x27d4eb2fu;
    return h ^ (h >> 14u);
}

// A number in -1 to 1 for each pair of whole numbers.
fn hash(p: vec2<i32>) -> f32 {
    return f32(scramble(p) & 0xffffffu) / 8388607.5 - 1.0;
}

fn arrow(p: vec2<i32>) -> vec2<f32> {
    let h = scramble(p);
    return vec2(f32(h & 0xffffu), f32(h >> 16u)) / 32767.5 - 1.0;
}

// Smooth noise in about -1 to 1 (x) and its slope along each axis (yz), at `p` cells from
// the corner of the cell `first`.
fn smooth_noise(p: vec2<f32>, first: vec2<i32>) -> vec3<f32> {
    let cell = floor(p);
    let i = vec2<i32>(cell) + first;
    let f = p - cell;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let ga = arrow(i);
    let gb = arrow(i + vec2(1, 0));
    let gc = arrow(i + vec2(0, 1));
    let gd = arrow(i + vec2(1, 1));
    let a = dot(ga, f);
    let b = dot(gb, f - vec2(1.0, 0.0));
    let c = dot(gc, f - vec2(0.0, 1.0));
    let d = dot(gd, f - vec2(1.0, 1.0));
    let k = a - b - c + d;
    let g = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd);
    return 1.7 * vec3(
        a + u.x * (b - a) + u.y * (c - a) + u.x * u.y * k,
        g + du * (vec2(b - a, c - a) + k * u.yx),
    );
}

// How much of a layer whose features are `size` across shows when a pixel covers `pixel`.
fn shown(size: f32, pixel: f32) -> f32 {
    return smoothstep(SPAN_NONE, SPAN_FULL, size / pixel);
}

// One layer of noise. Each is turned its own way so that no two line up. The slope is given
// for the length of a feature, so it is about as strong for a fine layer as for a broad one.
fn layer(at: vec2<f32>, l: Layer, pixel: f32) -> vec3<f32> {
    let size = l.shape.z;
    let strength = shown(size, pixel);
    if strength <= 0.0 {
        return vec3(0.0);
    }
    let c = l.shape.x;
    let s = l.shape.y;
    let p = vec2(c * at.x - s * at.y, s * at.x + c * at.y) / size + l.origin.xy;
    let n = smooth_noise(p, vec2<i32>(l.origin.zw));
    return strength * vec3(n.x, c * n.y + s * n.z, c * n.z - s * n.y);
}

// Flat-lying beds about `size` thick, each of its own tone: the tone in -1 to 1 (x) and
// how fast it changes going up, per `size` metres (y).
fn beds(height: f32, size: f32, seed: i32, pixel: f32) -> vec2<f32> {
    let strength = shown(size, pixel);
    if strength <= 0.0 {
        return vec2(0.0);
    }
    let q = height / size;
    let i = floor(q);
    let f = q - i;
    // The change from bed to bed is sharp, but never sharper than a pixel.
    let soft = clamp(1.5 * pixel / size, 0.14, 1.0);
    let t = clamp((f - 1.0 + soft) / soft, 0.0, 1.0);
    let low = hash(vec2(i32(i), seed));
    let high = hash(vec2(i32(i) + 1, seed));
    return strength * vec2(
        low + (high - low) * t * t * (3.0 - 2.0 * t),
        (high - low) * 6.0 * t * (1.0 - t) / soft,
    );
}
