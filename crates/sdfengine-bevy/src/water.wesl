// Draws the surface of the water. Calm water is clear, with the sky mirrored in it and a pattern of ripples.
// Fast water is white. It takes a few sines and one look at the sky for each pixel, so it is cheap, and only
// foam takes some noise.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import sdfengine_bevy::haze::under_water;
import sdfengine_bevy::light::{USUAL, lamps_at, sun_color, to_sun};
import sdfengine_bevy::noise::noise;
import sdfengine_bevy::sky::{sky_uv, soft_uv, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;

// The colour of clear water, and that of foam.
const TINT: vec3<f32> = vec3<f32>(0.030, 0.215, 0.245);
const FOAM: vec3<f32> = vec3<f32>(0.80, 0.90, 0.93);
// How much of what is below the water hides: at once, at most, and in how many metres it gets there by about
// two thirds.
const THINNEST: f32 = 0.10;
const THICKEST: f32 = 0.62;
const CLEAR_FOR: f32 = 4.5;
// What the surface mirrors when seen from under water.
const MIRRORED: vec3<f32> = vec3<f32>(0.07, 0.30, 0.36);
// Ripples per metre, times two pi.
const FINE: f32 = 4.2;
// How much of the sky shows in water seen from straight above.
const MIRROR: f32 = 0.07;
// Speed of the streaks in falling water, in metres per second.
const FALL: f32 = 12.0;
// How much white water hides at most.
const WHITE: f32 = 0.88;

// Ripples that run through each other: how steep they are along x and z, and how bright the light is that
// they gather, from 0 to 1.
fn ripples(p: vec2<f32>) -> vec3<f32> {
    let t = globals.time;
    var q = p * FINE;
    q += 0.9 * sin(q.yx * 0.7 + vec2(t * 0.9, -t * 0.7));
    q += 0.6 * sin(q.yx * 1.3 + vec2(-t * 1.1, t * 0.8));
    // Bright where neither is steep, which gives a net of thin lines.
    let bright = 1.0 - 0.5 * abs(sin(q.x) + sin(q.y));
    return vec3(cos(q), bright * bright * bright * bright);
}

// How white the water is, from 0 to 1. `pixel` is the size of a pixel in metres.
fn foam(p: vec3<f32>, foaminess: f32, upward: f32, pixel: f32) -> f32 {
    if foaminess < 0.02 { return 0.0; }
    // Detail that is finer than a few pixels would only flicker, so it fades to its average.
    let broad = 1.0 - smoothstep(0.15, 0.5, pixel);
    let fine = 1.0 - smoothstep(0.04, 0.15, pixel);
    var shape = 0.0;
    // Streaks where it falls, much longer than wide, in bunches of all widths.
    if upward < 1.0 {
        let q = p + vec3(0.0, globals.time * FALL, 0.0);
        let bunches = noise(q * vec3(0.9, 0.10, 0.9)) - 0.5;
        let streaks = noise(q * vec3(2.6, 0.32, 2.6) + 7.0) - 0.5;
        let threads = noise(q * vec3(8.0, 0.9, 8.0) + 19.0) - 0.5;
        shape += (1.0 - upward) * (0.7 * bunches + 0.6 * streaks * broad + 0.45 * threads * fine);
    }
    // Patches where it rushes.
    if upward > 0.0 {
        let t = globals.time;
        let patches = noise(vec3(p.x * 1.6, t * 0.8, p.z * 1.6)) - 0.5;
        let bubbles = noise(vec3(p.x * 6.0, t * 1.5, p.z * 6.0) + 11.0) - 0.5;
        shape += upward * (0.8 * patches * broad + 0.6 * bubbles * fine);
    }
    return smoothstep(-0.35, 0.45, shape + 0.7 * foaminess - 0.65) * smoothstep(0.02, 0.2, foaminess);
}

// The light from all around. Not quite as colourful as it is, or the water would lose its own colour.
fn around_water() -> vec3<f32> {
    let light = textureSampleLevel(sky_texture, sky_sampler, soft_uv(vec3(0.0, 1.0, 0.0)), 0.0).rgb;
    return mix(vec3(dot(light, vec3(0.333))), light, 0.5) * 1.6 + 0.05;
}

// The surface seen from under water. Straight above, the sky shows through. Farther off, all light comes
// back down, so there it mirrors the water below. Ripples move the edge between the two.
fn from_below(in: VertexOutput, look: vec3<f32>, near: f32, pattern: vec3<f32>, normal: vec3<f32>) -> vec4<f32> {
    // Falling water is thin, and has its other side for that.
    if normal.y < 0.3 { discard; }
    let bent = normalize(normal - vec3(pattern.x, 0.0, pattern.y) * near * 0.14);
    let facing = clamp(dot(look, bent), 0.0, 1.0);
    // Light bends by 1.33 on its way out. Past 1, it can't get out.
    let slant = 1.33 * sqrt(1.0 - facing * facing);
    let mirror = smoothstep(0.75, 1.02, slant);
    let lines = pattern.z * near;
    let below = MIRRORED * (0.75 + 0.5 * lines);
    let through = vec3(0.75, 0.95, 1.0) * (0.6 + 0.8 * lines);
    let alpha = mix(0.22 + 0.35 * lines, 0.90, mirror);
    let far = distance(view.world_position, in.world_position.xyz);
    return vec4(under_water(to_screen(mix(through, below, mirror) * min(around_water() + 0.7 * sun_color(vec3(1.0)), vec3(1.0))), far), alpha);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;
    let look = -normalize(to_eye);
    // From 0 to 1, and in metres. See `Surface` in water_surface.rs.
    let foaminess = in.uv.x;
    let depth = in.uv.y;
    var normal = normalize(in.world_normal);
    let upward = smoothstep(0.4, 0.8, normal.y);

    // Where ripples are smaller than a few pixels, they would only flicker.
    let across = max(length(dpdx(p.xz)), length(dpdy(p.xz))) * FINE;
    let near = upward * (1.0 - smoothstep(0.3, 1.2, across));
    let pattern = ripples(p.xz);
    // Before any branch, as WebGPU wants it.
    let pixel = length(fwidth(p));
    if !is_front { return from_below(in, look, near, pattern, normal); }
    normal = normalize(normal - vec3(pattern.x, 0.0, pattern.y) * near * (0.05 + 0.12 * foaminess));

    let facing = max(-dot(look, normal), 0.0);
    // Real water mirrors a little less than this.
    let fresnel = MIRROR + (1.0 - MIRROR) * pow(1.0 - facing, 4.0);
    var dir = reflect(look, normal);
    dir.y = abs(dir.y);
    let sky = textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb;
    let lamps = lamps_at(p, normal, normal, -look, 0.2, in.position.xy);
    let glint = pow(max(dot(dir, to_sun()), 0.0), 220.0) * 5.0 * sun_color(vec3(1.0)) + lamps.gleam * 0.04;
    let lit = around_water() + 0.6 * (max(dot(normal, to_sun()), 0.0) * sun_color(vec3(1.0)) + lamps.matte / USUAL);

    // Looking across the water, there is more of it in the way.
    let passed = depth / max(facing, 0.35);
    let tinted = THINNEST + (THICKEST - THINNEST) * (1.0 - exp(-passed / CLEAR_FOR));
    let lines = 0.22 * pattern.z * near;

    let white = WHITE * foam(p, foaminess, upward, pixel);

    // Each layer hides a part of those below it, and the last is the ground.
    var alpha = tinted;
    var light = TINT * lit * tinted;
    light = mix(light, sky, fresnel);
    alpha = mix(alpha, 1.0, fresnel);
    let added = lines * lit + glint;
    light += FOAM * lines * lit + glint;
    alpha = max(alpha, min(max(added.r, max(added.g, added.b)), 1.0));
    light = mix(light, FOAM * (0.45 + 0.6 * lit), white);
    alpha = mix(alpha, 1.0, white);
    // `light` already has its share, and blending would take that off again.
    let color = to_screen(light / max(alpha, 1e-3) * 1.4);
    return vec4(under_water(color, length(to_eye)), alpha);
}
