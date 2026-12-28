// The sky photograph, packed by tools/make_sky.py, and other sums with light. Shared by the background,
// the mirrors and the materials.

const PI: f32 = 3.14159265;
// These two undo the packing, so they must match tools/make_sky.py.
const MAX: f32 = 32.0;
const SCALE: f32 = 4.0;
// Turns the photograph so that its sun stands where the scene's sunlight comes from.
const TURN: f32 = 0.1975;
const EXPOSURE: f32 = 2.0;
// Average light along the photograph's horizon. The fog in main.rs is the same colour.
const HAZE: vec3<f32> = vec3<f32>(0.84, 0.90, 1.09);

// Where a direction falls on the photograph, which only covers the half above the horizon.
fn sky_uv(dir: vec3<f32>) -> vec2<f32> {
    let around = atan2(dir.x, -dir.z) / (2.0 * PI);
    let up = asin(clamp(dir.y, 0.0, 1.0)) / (0.5 * PI);
    return vec2(around + TURN, 1.0 - up);
}

// Turns the colour stored for a direction back into light, fading into the haze at the horizon.
fn unpack_sky(stored: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let light = (exp2(stored * log2(1.0 + MAX * SCALE)) - 1.0) / SCALE * EXPOSURE;
    return mix(HAZE, light, smoothstep(0.0, 0.08, dir.y));
}

// Fits any amount of light into what a screen can show.
fn to_screen(light: vec3<f32>) -> vec3<f32> {
    return 1.0 - exp(-light);
}

fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    return select(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, color <= vec3(0.04045));
}
