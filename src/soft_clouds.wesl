// Soft cumulus clouds that drift over the ocean. Each ray goes through the layer they are in, step by step, and gathers
// the light that comes out of them: from the sun, and from the planet and the moons in their own colours. It is too
// much work for every pixel of the screen, so `sky_map.rs` keeps an image of them, and `cloud_image.wesl` looks them
// up there. The painted ones in `clouds.wesl` are the other type.

import sdfengine::cloud_image::up_to;
import sdfengine_bevy::noise::{hash, noise};
import sdfengine::now::{ALTITUDE, HOME, Heavens};

const STEPS: i32 = 40;
// How much light a metre of cloud holds back.
const THICK: f32 = 0.016;

// Like noise, but made of round lumps with sharp folds between them.
fn lumps(p: vec3<f32>) -> f32 {
    let n = 2.0 * noise(p) - 1.0;
    return 1.0 - sqrt(n * n + 0.004);
}

// How much cloud there is at a point, in metres from the eye. `fine` is how much of the small lumps to work out.
fn density(h: Heavens, p: vec3<f32>, fine: f32) -> f32 {
    let high = length(p + vec3(0.0, HOME + ALTITUDE, 0.0)) - HOME;
    let level = (high - h.soft_clouds.x) / (h.soft_clouds.y - h.soft_clouds.x);
    if level < 0.0 || level > 1.0 { return 0.0; }
    let q = vec3(p.x - h.clouds.z, high, p.z - h.clouds.w) / h.soft_clouds.z;
    let t = h.more.y;
    // Where there are any, and how high they tower there.
    let where_at = noise(vec3(q.xz / 760.0, t * 0.0035)) * 0.62 + noise(vec3(q.zx / 330.0 + 31.0, t * 0.006)) * 0.38;
    let some = where_at - mix(0.88, 0.52, h.soft_clouds.w);
    if some <= 0.0 { return 0.0; }
    // Flat below, round on top.
    var body = sqrt(min(some * 3.4, 1.0)) - level;
    if body <= 0.0 { return 0.0; }
    body = min(body * 1.5, 1.0);
    let rise = vec3(0.0, -t * 1.2, 0.0);
    var gone = 0.62 * (1.0 - lumps((q + rise) / 150.0));
    if fine > 0.0 {
        gone += fine * (0.32 * (1.0 - lumps((q + rise) / 62.0)) + 0.18 * (1.0 - lumps((q + rise * 1.5) / 27.0)));
    } else {
        gone += 0.2;
    }
    return clamp((body - gone) * 3.2, 0.0, 1.0) * smoothstep(0.0, 0.07, level);
}

// The light that comes towards us from a point in a cloud, from one source.
fn glow_through(h: Heavens, p: vec3<f32>, dir: vec3<f32>, to: vec3<f32>, light: vec3<f32>) -> vec3<f32> {
    // What is in the way.
    let deep = (density(h, p + to * 45.0, 0.0) * 80.0 + density(h, p + to * 170.0, 0.0) * 170.0) * THICK;
    // Drops send most of it on ahead, so edges light up in front of its source.
    let ahead = max(dot(dir, to), 0.0);
    let ahead2 = ahead * ahead;
    let direct = exp(-deep * 1.5) * (0.55 + 2.4 * ahead2 * ahead2 * ahead2);
    // The rest is thrown about inside, comes through far thicker parts, and mixes with that of the others.
    let soaked = 0.55 * exp(-deep * 0.36);
    // A cloud in front of a halo takes most of its colour from that.
    let close = max(1.0 - acos(clamp(dot(dir, to), -1.0, 1.0)) / 2.2, 0.0);
    return light * (direct + soaked) * (0.16 + 1.5 * close * close);
}

// The clouds in one direction: their light, and how much they hide of what is behind.
fn draw_soft_clouds(h: Heavens, dir: vec3<f32>, at: vec2<f32>) -> vec4<f32> {
    let from_here = up_to(dir, h.soft_clouds.x);
    let to_there = up_to(dir, h.soft_clouds.y);
    // Far ones fade into the air.
    let clear = exp(-pow(from_here / 5600.0, 4.0));
    if h.soft_clouds.w <= 0.0 || clear < 0.01 { return vec4(0.0); }
    let stride = (to_there - from_here) / f32(STEPS);
    // Starts somewhere else for each pixel, or the steps would show.
    let first = fract(52.9829189 * fract(dot(at, vec2(0.06711056, 0.00583715))));

    var towards = array<vec3<f32>, 4>(h.sun.xyz, normalize(h.planet.xyz), normalize(h.moon_a.xyz), normalize(h.moon_b.xyz));
    var lights = array<vec3<f32>, 4>(
        h.sunlight.rgb * h.sunlight.w * 1.7 * h.more.z,
        h.glows[0].rgb * 1.7, h.glows[1].rgb * 1.7, h.glows[2].rgb * 1.7);
    for (var n = 1; n < 4; n++) {
        // Those below the horizon are behind the ocean.
        lights[n] *= smoothstep(-0.35, 0.0, towards[n].y);
    }

    var sum = vec3(0.0);
    var left = 1.0;
    for (var n = 0; n < STEPS; n++) {
        let p = dir * (from_here + (f32(n) + first) * stride);
        let here = density(h, p, 1.0);
        if here <= 0.0 { continue; }
        // From above more than from below.
        let level = (length(p + vec3(0.0, HOME + ALTITUDE, 0.0)) - HOME - h.soft_clouds.x) / (h.soft_clouds.y - h.soft_clouds.x);
        var light = max(h.soft[0].rgb + h.soft[2].rgb * (level * 1.4 - 0.4), vec3(0.0)) * 0.18;
        for (var k = 0; k < 4; k++) {
            if max(lights[k].r, max(lights[k].g, lights[k].b)) > 0.01 {
                light += glow_through(h, p, dir, towards[k], lights[k]);
            }
        }
        let passes = exp(-here * stride * THICK);
        sum += left * (1.0 - passes) * light;
        left *= passes;
        if left < 0.01 { break; }
    }
    let solid = (1.0 - left) * clear;
    return vec4(sum * clear, solid);
}
