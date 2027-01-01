// What the shaders of the sky know about this moment. `heavens.rs` works it out and has the same struct, with
// explanations.

struct Heavens {
    sun: vec4<f32>,
    planet: vec4<f32>,
    moon_a: vec4<f32>,
    moon_b: vec4<f32>,
    ring: vec4<f32>,
    sun_glow: vec4<f32>,
    glows: array<vec4<f32>, 3>,
    empty: vec4<f32>,
    empty_low: vec4<f32>,
    ocean: vec4<f32>,
    sunlight: vec4<f32>,
    soft: array<vec4<f32>, 4>,
    more: vec4<f32>,
    clouds: vec4<f32>,
}

// How far apart two directions are, in radians.
fn apart(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return acos(clamp(dot(a, b), -1.0, 1.0));
}
