// Draws the surface of the water, with ripples, the sky mirrored in it, and foam where it moves.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import sdfengine::sky::{sky_uv, unpack_sky, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> sun: vec4<f32>;

const DEEP: vec3<f32> = vec3<f32>(0.020, 0.115, 0.135);
const SHALLOW: vec3<f32> = vec3<f32>(0.060, 0.240, 0.250);
const FOAM: vec3<f32> = vec3<f32>(0.80, 0.90, 0.93);
// Speed of the streaks in falling water, in metres per second.
const FALL: f32 = 14.0;

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2(0.0, 1.0);
    return mix(
        mix(hash(i), hash(i + e.yx), u.x),
        mix(hash(i + e.xy), hash(i + e.yy), u.x),
        u.y,
    );
}

// Height of the ripples, which run in two directions.
fn ripples(p: vec2<f32>, near: f32) -> f32 {
    let t = globals.time;
    return noise(p * 0.55 + vec2(t * 0.35, t * 0.2)) + 0.5 * near * noise(p * 1.7 - vec2(t * 0.5, -t * 0.4));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xyz;
    let to_eye = view.world_position - p;
    let far = length(to_eye);
    let look = -to_eye / far;
    let foaminess = in.uv.x;
    var normal = normalize(in.world_normal);
    let upward = smoothstep(0.4, 0.8, normal.y);

    // Ripples would only flicker far away.
    let e = 0.15;
    let near = clamp(1.3 - far / 90.0, 0.0, 1.0);
    let here = ripples(p.xz, near);
    let slope = vec2(
        ripples(p.xz + vec2(e, 0.0), near) - here,
        ripples(p.xz + vec2(0.0, e), near) - here,
    ) / e;
    let strength = (0.05 + 0.2 * foaminess) * upward / (1.0 + far * 0.03);
    normal = normalize(normal - vec3(slope.x, 0.0, slope.y) * strength);

    let facing = max(-dot(look, normal), 0.0);
    let fresnel = 0.03 + 0.97 * pow(1.0 - facing, 5.0);
    var dir = reflect(look, normal);
    dir.y = abs(dir.y);
    let sky = unpack_sky(textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb, dir);
    let glint = pow(max(dot(dir, sun.xyz), 0.0), 220.0) * 5.0;
    let lit = 0.55 + 0.6 * max(dot(normal, sun.xyz), 0.0);
    let body = mix(SHALLOW, DEEP, in.uv.y) * lit;
    var light = mix(body, sky, fresnel) + glint;

    // Foam: patches on top, and streaks that run down the sides.
    let along = p.x + p.z;
    let falling = vec2(along * 2.2, p.y * 0.35 + globals.time * FALL * 0.35);
    let streaks = 0.6 * noise(falling) + 0.4 * noise(falling * vec2(2.7, 2.1) + 5.0);
    let patches = noise(p.xz * 1.6 + globals.time * 0.8) * 0.6 + noise(p.xz * 4.5 - globals.time) * 0.4;
    let pattern = mix(streaks, patches, upward);
    let foam = smoothstep(0.75, 0.25, pattern + 0.62 - foaminess * 0.62);
    light = mix(light, FOAM * (0.45 + 0.6 * lit), foam);

    let clear = mix(0.72, 0.94, in.uv.y);
    let alpha = max(max(clear, fresnel), foam);
    return vec4(to_screen(light * 1.4), alpha);
}
