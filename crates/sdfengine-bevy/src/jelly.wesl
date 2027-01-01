// Draws jelly: wet, with the sky mirrored in it, light that gets far into it, and bubbles inside. Those belong to
// the shape at rest, so they move and stretch along with it.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::shadows::fetch_directional_shadow;
import sdfengine_bevy::light::{USUAL, lamps_at, sun_color, to_sun};
import sdfengine_bevy::noise::{hash, noise};
import sdfengine_bevy::sky::{sky_uv, soft_uv, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;
// Linear.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> color: vec4<f32>;

// How much the way of light bends where it goes in.
const BENDS: f32 = 0.74;
// One bubble may be in each cube of this size, in metres. How many are, and how many layers deep one can see.
const ROOM: f32 = 0.16;
const BUBBLES: f32 = 0.45;
const LAYERS: i32 = 5;

// Turns a direction in the world into one in the shape at rest, by how both change across the screen here.
fn at_rest(dir: vec3<f32>, p_x: vec3<f32>, p_y: vec3<f32>, r_x: vec3<f32>, r_y: vec3<f32>) -> vec3<f32> {
    let out = cross(p_x, p_y);
    let rest_out = cross(r_x, r_y);
    let area = max(dot(out, out), 1e-20);
    let a = dot(cross(dir, p_y), out) / area;
    let b = dot(cross(p_x, dir), out) / area;
    let c = dot(dir, out) / sqrt(area);
    return a * r_x + b * r_y + c * normalize(rest_out + vec3(1e-20));
}

// The light that bubbles along this way add. Both are in the shape at rest, and `dir` is about 1 long.
fn bubbles(start: vec3<f32>, dir: vec3<f32>) -> f32 {
    var light = 0.0;
    for (var i = 0; i < LAYERS; i++) {
        let p = start + dir * (f32(i) + 0.5) * ROOM;
        let room = floor(p / ROOM);
        let size = hash(room + 3.7);
        if size > BUBBLES {
            continue;
        }
        let radius = ROOM * mix(0.06, 0.2, size / BUBBLES);
        let middle = (room + mix(vec3(0.25), vec3(0.75), vec3(hash(room), hash(room + 11.3), hash(room + 23.9)))) * ROOM;
        let along = dot(middle - start, dir) / dot(dir, dir);
        let off = distance(start + dir * along, middle) / radius;
        // Bright at the rim, as light glances off there.
        let rim = smoothstep(0.45, 0.9, off) * (1.0 - smoothstep(0.9, 1.0, off));
        light += (0.12 * (1.0 - smoothstep(0.9, 1.0, off)) + rim) * exp(-0.55 * f32(i)) * step(radius, along);
    }
    return light;
}

fn sky(dir: vec3<f32>) -> vec3<f32> {
    return textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position;
    let rest = in.color.xyz;
    let normal = normalize(in.world_normal);
    let look = normalize(p.xyz - view.world_position);
    let facing = max(-dot(look, normal), 0.0);
    let sunny = dot(normal, to_sun());
    var shaded = 0.0;
    if sunny > -0.3 {
        let depth = (view.view_from_world * p).z;
        shaded = fetch_directional_shadow(0u, p, normal, depth, in.position.xy);
    }

    // Light comes out all around where it went in, so shade is soft, and thin edges are the brightest.
    let around = textureSampleLevel(sky_texture, sky_sampler, soft_uv(normal), 0.0).rgb * 1.8;
    let wrapped = max((sunny + 0.45) / 1.45, 0.0) * mix(0.35, 1.0, shaded);
    // Sunlight from behind.
    let through = pow(max(dot(look, to_sun()), 0.0), 3.0) * 0.9;
    let edge = pow(1.0 - facing, 2.0);
    let cloudy = mix(0.82, 1.12, noise(rest * 3.0));
    // The further light goes, the purer its colour gets.
    let deep = pow(color.rgb, vec3(1.35));
    let body = mix(deep, sqrt(color.rgb) * 0.8, 0.10 + 0.45 * edge) * cloudy;
    let lamps = lamps_at(p.xyz, normal, normal, -look, 0.2, in.position.xy);
    var light = body * (0.55 * around + (1.05 * wrapped + through) * sun_color(vec3(1.0)) + lamps.matte / USUAL);

    let inwards = refract(look, normal, BENDS);
    let dir = at_rest(inwards, dpdx(p.xyz), dpdy(p.xyz), dpdx(rest), dpdy(rest));
    let far = distance(p.xyz, view.world_position);
    let near = 1.0 - smoothstep(8.0, 16.0, far);
    light += (sqrt(color.rgb) + 0.15) * bubbles(rest, dir) * near * (0.3 * around + 0.7 * wrapped * sun_color(vec3(1.0))) * 0.7;

    var mirrored = reflect(look, normal);
    mirrored.y = abs(mirrored.y);
    let fresnel = 0.03 + 0.97 * pow(1.0 - facing, 5.0);
    let glint = pow(max(dot(mirrored, to_sun()), 0.0), 260.0) * 1.6 * shaded * sun_color(vec3(1.0)) + lamps.gleam * 0.04;
    return vec4(to_screen(mix(light, min(sky(mirrored), vec3(3.0)), fresnel * 0.6) + glint), 1.0);
}
