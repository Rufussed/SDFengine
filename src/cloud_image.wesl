// Where the soft clouds are on their image, and how to look them up there. `soft_clouds.wesl` draws them.

import sdfengine::now::{ALTITUDE, HOME, Heavens};
import sdfengine_bevy::sky::PI;

// Their image begins straight up and ends at this angle below level, in radians. It is drawn in as many parts as
// `drawn` has. These must match sky_map.rs.
const CLOUDS_END: f32 = 0.24;
const CLOUDS_SIZE: vec2<f32> = vec2<f32>(2048.0, 512.0);

// How far away something at that height above the ocean is.
fn up_to(dir: vec3<f32>, high: f32) -> f32 {
    let here = HOME + ALTITUDE;
    let b = dir.y * here;
    return sqrt(b * b + (high - ALTITUDE) * (2.0 * HOME + high + ALTITUDE)) - b;
}

// Where a direction is on the image of the clouds.
fn cloud_uv(dir: vec3<f32>) -> vec2<f32> {
    let around = atan2(dir.x, -dir.z) / (2.0 * PI) + 0.5;
    let down = acos(clamp(dir.y, -1.0, 1.0)) / (0.5 * PI + CLOUDS_END);
    return vec2(around, clamp(down, 0.5 / CLOUDS_SIZE.y, 1.0 - 0.5 / CLOUDS_SIZE.y));
}

// And the other way around.
fn cloud_dir(uv: vec2<f32>) -> vec3<f32> {
    let around = (uv.x - 0.5) * 2.0 * PI;
    let down = uv.y * (0.5 * PI + CLOUDS_END);
    return vec3(sin(around) * sin(down), cos(down), -cos(around) * sin(down));
}

// The clouds in one direction: their light, and how much they hide of what is behind.
fn soft_clouds(h: Heavens, image: texture_2d<f32>, image_sampler: sampler, dir: vec3<f32>) -> vec4<f32> {
    if dir.y < -CLOUDS_END { return vec4(0.0); }
    let uv = cloud_uv(dir);
    // The wind has moved them since this part was drawn. Without this, they would move in little jumps.
    let part = min(i32(uv.y * 32.0), 31);
    var moved = h.clouds.zw - h.drawn[part].zw;
    // After a skip in time, the picture is of something else.
    if dot(moved, moved) > 160000.0 { moved = vec2(0.0); }
    let place = dir * up_to(dir, mix(h.soft_clouds.x, h.soft_clouds.y, 0.3)) - vec3(moved.x, 0.0, moved.y);
    let middle = cloud_uv(normalize(place));
    // Four looks between the pixels take out the grain that `soft_clouds.wesl` makes.
    let step = 0.8 / CLOUDS_SIZE;
    var sum = vec4(0.0);
    for (var n = 0; n < 4; n++) {
        let corner = vec2(f32(n & 1) * 2.0 - 1.0, f32(n >> 1u) * 2.0 - 1.0);
        sum += textureSampleLevel(image, image_sampler, middle + corner * step, 0.0);
    }
    return sum * 0.25;
}
