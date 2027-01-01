// Draws the sky into the images that everything else looks it up in. See `sky_map.rs`.

import sdfengine::cloud_image::{CLOUDS_SIZE, cloud_dir};
import sdfengine::heavens::{heavens, soft_light};
import sdfengine::now::Heavens;
import sdfengine_bevy::sky::{MAP, PI, SKY_ROWS, sky_uv, to_screen};
import sdfengine::soft_clouds::draw_soft_clouds;

@group(0) @binding(0) var<storage, read> now: Heavens;

struct Side {
    // Which way the middle of the picture is, across and down. The last part of the first is how blurred it is.
    ahead: vec4<f32>,
    across: vec4<f32>,
    down: vec4<f32>,
}
@group(0) @binding(1) var<uniform> side: Side;
// What is drawn from: the clouds for the sky, and the sky for the cube.
@group(0) @binding(2) var map: texture_2d<f32>;
@group(0) @binding(3) var map_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) n: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers all of the picture.
    return vec4(f32(n & 1u) * 4.0 - 1.0, f32(n >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

// The soft clouds in all directions where there can be any.
@fragment
fn all_clouds(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return draw_soft_clouds(now, cloud_dir(at.xy / CLOUDS_SIZE), at.xy);
}

// All directions at once.
@fragment
fn unrolled(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let around = (at.x / MAP.x - 0.5) * 2.0 * PI;
    if at.y > SKY_ROWS {
        let height = 1.0 - 2.0 * (at.y - SKY_ROWS - 0.5) / (MAP.y - SKY_ROWS - 1.0);
        let level = sqrt(max(1.0 - height * height, 0.0));
        return vec4(soft_light(now, vec3(sin(around) * level, height, -cos(around) * level)), 1.0);
    }
    let down = at.y / SKY_ROWS * PI;
    let dir = vec3(sin(around) * sin(down), cos(down), -cos(around) * sin(down));
    return vec4(heavens(now, map, map_sampler, vec3(0.0, 20.0, 0.0), dir, PI / SKY_ROWS), 1.0);
}

// One side of a cube of what a mirror shows, blurred for rougher ones.
@fragment
fn cube_side(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = side.across.w;
    let place = at.xy / size * 2.0 - 1.0;
    let dir = normalize(side.ahead.xyz + side.across.xyz * place.x + side.down.xyz * place.y);
    let one = normalize(cross(dir, select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(dir.y) > 0.9)));
    let other = cross(dir, one);
    var sum = vec3(0.0);
    for (var n = 0; n < 24; n++) {
        let out = sqrt((f32(n) + 0.5) / 24.0) * side.ahead.w;
        let turn = f32(n) * 2.3999632;
        let bent = normalize(dir + (one * cos(turn) + other * sin(turn)) * out);
        // Cubes are seen from inside, which turns front and back around.
        sum += textureSampleLevel(map, map_sampler, sky_uv(bent * vec3(1.0, 1.0, -1.0)), 0.0).rgb;
    }
    return vec4(to_screen(sum / 24.0), 1.0);
}
