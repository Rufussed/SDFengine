// What the shaders of the sky know about this moment. `heavens.rs` works it out and has the same struct, with
// explanations.

// The radius of the planet we are on, in metres, and how high above its ocean a level's ground is. A real one is far
// bigger, but then nobody would see that it is round.
const HOME: f32 = 9000.0;
// `SEA` in the engine's physics.rs is the same.
const ALTITUDE: f32 = 210.0;

struct Heavens {
    sun: vec4<f32>,
    planet: vec4<f32>,
    moon_a: vec4<f32>,
    moon_b: vec4<f32>,
    ring: vec4<f32>,
    sun_glow: vec4<f32>,
    sun_far: vec4<f32>,
    sun_near: vec4<f32>,
    glows: array<vec4<f32>, 3>,
    empty: vec4<f32>,
    empty_low: vec4<f32>,
    ocean: vec4<f32>,
    sunlight: vec4<f32>,
    soft: array<vec4<f32>, 4>,
    more: vec4<f32>,
    clouds: vec4<f32>,
    painted_clouds: vec4<f32>,
    soft_clouds: vec4<f32>,
    ripples: array<vec4<f32>, 16>,
    drawn: array<vec4<f32>, 32>,
}

// How far apart two directions are, in radians.
fn apart(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return acos(clamp(dot(a, b), -1.0, 1.0));
}
