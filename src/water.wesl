// Draws the surface of the water. Calm water is clear, with the sky mirrored in it and a pattern of ripples.
// Fast water is white. It takes a few sines and one look at the sky for each pixel, so it is cheap.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import sdfengine::sky::{sky_uv, unpack_sky, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> sun: vec4<f32>;

// The colour of clear water, and that of foam.
const TINT: vec3<f32> = vec3<f32>(0.030, 0.215, 0.245);
const FOAM: vec3<f32> = vec3<f32>(0.80, 0.90, 0.93);
// How much of what is below the water hides: at once, at most, and in how many metres it gets there by about
// two thirds.
const THINNEST: f32 = 0.10;
const THICKEST: f32 = 0.62;
const CLEAR_FOR: f32 = 4.5;
// Ripples per metre, times two pi.
const FINE: f32 = 4.2;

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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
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
    normal = normalize(normal - vec3(pattern.x, 0.0, pattern.y) * near * (0.05 + 0.12 * foaminess));

    let facing = max(-dot(look, normal), 0.0);
    let fresnel = 0.03 + 0.97 * pow(1.0 - facing, 5.0);
    var dir = reflect(look, normal);
    dir.y = abs(dir.y);
    let sky = unpack_sky(textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb, dir);
    let glint = pow(max(dot(dir, sun.xyz), 0.0), 220.0) * 5.0;
    let lit = 0.55 + 0.6 * max(dot(normal, sun.xyz), 0.0);

    // Looking across the water, there is more of it in the way.
    let passed = depth / max(facing, 0.35);
    let tinted = THINNEST + (THICKEST - THINNEST) * (1.0 - exp(-passed / CLEAR_FOR));
    let lines = 0.22 * pattern.z * near;

    // White streaks where it falls, and patches where it rushes.
    let streaks = 0.5 + 0.5 * sin((p.x + p.z) * 9.0 + 1.5 * sin(p.y * 2.0 + globals.time * 9.0));
    let broken = mix(streaks, pattern.z, upward);
    let foam = smoothstep(0.75, 0.25, broken + 0.62 - foaminess * 0.62) * smoothstep(0.02, 0.2, foaminess);

    // Each layer hides a part of those below it, and the last is the ground.
    var alpha = tinted;
    var light = TINT * lit * tinted;
    light = mix(light, sky, fresnel);
    alpha = mix(alpha, 1.0, fresnel);
    let added = lines * lit + glint;
    light += FOAM * lines * lit + glint;
    alpha = max(alpha, min(added, 1.0));
    light = mix(light, FOAM * (0.45 + 0.6 * lit), foam);
    alpha = mix(alpha, 1.0, foam);
    // `light` already has its share, and blending would take that off again.
    return vec4(to_screen(light / max(alpha, 1e-3) * 1.4), alpha);
}
