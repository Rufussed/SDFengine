// The painted type of clouds: a few cumulus clouds near the horizon, like those in a painted picture: a heap of round puffs that cover each other,
// from the back at the top to the front at the foot, and a tail of thin ones. The sun, the planet and the moons light
// each puff in their own colours.

import sdfengine_bevy::noise::{hash, noise};
import sdfengine::now::{Heavens, apart};
import sdfengine_bevy::sky::PI;

// How many puffs are in the heap and in the tail.
const HEAP: i32 = 26;
const TAIL: i32 = 18;

// In the sun: the shady side, the bright one, and where it is brightest.
const SHADY: vec3<f32> = vec3<f32>(1.45, 1.00, 1.60);
const WARM: vec3<f32> = vec3<f32>(1.90, 1.02, 0.72);
const HOT: vec3<f32> = vec3<f32>(2.60, 2.00, 1.60);

fn random(cloud: i32, what: i32) -> f32 {
    return hash(vec3(f32(cloud) * 17.3 + 5.1, f32(what) * 7.7 + 2.3, 4.7));
}

// How much of a cloud is there at the moment, from 0 to 1. Each comes and goes in its own time.
fn presence(cloud: i32, t: f32) -> f32 {
    let wave = sin(t / mix(60.0, 130.0, random(cloud, 1)) + random(cloud, 2) * 2.0 * PI);
    return smoothstep(-0.05, 0.30, wave);
}

// What a point of a cloud looks like, as far as the puffs up to now go.
struct Painted {
    // Which way the puff faces: right, up and towards us.
    normal: vec3<f32>,
    // How far outside of the cloud it is.
    gap: f32,
    // How far it is from the puffs in front of it.
    shadow: f32,
}

// Paints a puff over what was there before.
fn paint(before: Painted, p: vec2<f32>, centre: vec2<f32>, radius: f32, squash: vec2<f32>) -> Painted {
    var now = before;
    let off = (p - centre) * squash / radius;
    let out = length(off);
    let far = (out - 1.0) * radius;
    now.gap = min(now.gap, far);
    if out < 1.0 {
        now.normal = vec3(off, sqrt(1.0 - out * out));
        now.shadow = 10.0;
    } else {
        now.shadow = min(now.shadow, far);
    }
    return now;
}

// One cloud, in front of nothing. `many` is how many there are all around, and `px` the size
// of a pixel in radians.
fn one_cloud(h: Heavens, cloud: i32, dir: vec3<f32>, many: i32, px: f32) -> vec4<f32> {
    let t = h.more.y;
    let there = presence(cloud, t);
    if there <= 0.0 { return vec4(0.0); }
    let size = mix(0.045, 0.085, random(cloud, 3)) * (0.75 + 0.25 * there) * h.painted_clouds.y;
    let bearing = (f32(cloud) + 0.7 * random(cloud, 4)) * 2.0 * PI / f32(many) + h.clouds.x;
    let high = mix(h.painted_clouds.z, h.painted_clouds.w, random(cloud, 5));
    // The place on a canvas that faces us where the cloud is.
    let across = vec3(cos(bearing), 0.0, sin(bearing));
    let middle = vec3(sin(bearing) * cos(high), sin(high), -cos(bearing) * cos(high));
    if dot(dir, middle) <= 0.0 { return vec4(0.0); }
    var p = vec2(dot(dir, across), dot(dir, cross(across, middle))) / size;
    if p.x < -1.85 || p.x > 2.5 || p.y < -0.5 || p.y > 1.7 {
        // Those with a tail on the left.
        if p.x < -2.5 || p.x > 1.85 || p.y < -0.5 || p.y > 1.7 { return vec4(0.0); }
    }
    let side = select(-1.0, 1.0, random(cloud, 6) > 0.5);
    p.x *= side;
    // A hand that isn't quite steady.
    let seed = f32(cloud) * 13.0;
    p += (vec2(noise(vec3(p * 4.0, seed + t * 0.02)), noise(vec3(p.yx * 4.0, seed + 50.0 + t * 0.02))) - 0.5) * 0.10;

    var seen = Painted(vec3(0.0, 0.0, 1.0), 10.0, 10.0);
    for (var n = 0; n < TAIL; n++) {
        let out = 1.0 - f32(n) / f32(TAIL - 1);
        let centre = vec2(mix(0.1, 2.05, out), (random(cloud, 80 + n) - 0.35) * 0.22 * (1.0 - 0.6 * out) + 0.02);
        let radius = mix(0.24, 0.035, pow(out, 0.8)) * mix(0.75, 1.25, random(cloud, 60 + n));
        seen = paint(seen, p, centre, radius, vec2(mix(0.75, 0.33, out), 1.15));
    }
    let tall = mix(0.80, 1.20, random(cloud, 8));
    let wide = mix(0.55, 0.78, random(cloud, 9));
    for (var n = 0; n < HEAP; n++) {
        let low = f32(n) / f32(HEAP - 1);
        let up = 1.0 - low;
        let half = 0.06 + wide * sqrt(1.0 - pow(up, 1.7));
        let along = fract(f32(n) * 0.618034 + random(cloud, 7));
        let centre = vec2(
            mix(-0.45 - half, -0.45 + half * 1.15, along),
            up * tall + (random(cloud, 40 + n) - 0.5) * 0.08);
        // They slowly well up and sink back.
        let swell = 1.0 + 0.06 * sin(t * 0.11 + f32(n) * 2.4);
        let radius = mix(0.17, 0.36, random(cloud, 20 + n)) * mix(0.9, 1.1, low) * swell;
        seen = paint(seen, p, centre, radius, vec2(1.0));
    }
    let blur = px / size;
    let cover = smoothstep(blur, -blur, seen.gap);
    if cover <= 0.0 { return vec4(0.0); }

    // It is darker right behind another puff, and at the foot.
    let fold = 1.0 - smoothstep(0.0, 0.10, seen.shadow);
    let foot = smoothstep(0.62, -0.12, p.y);
    let open = (1.0 - 0.62 * foot) * (1.0 - 0.40 * fold);
    let edge = 1.0 - seen.normal.z;
    let right = normalize(cross(dir, vec3(0.0, 1.0, 0.0)));
    let normal = normalize(right * seen.normal.x * side + cross(right, dir) * seen.normal.y - dir * seen.normal.z * 0.7);

    // The light from all around is violet in the shade, as painters like it.
    let around = max(h.soft[0].rgb + h.soft[2].rgb * normal.y, vec3(0.0));
    let level = dot(around, vec3(0.3, 0.5, 0.2));
    var light = mix(around, level * SHADY, 0.75) * 1.05 * (1.0 - 0.25 * foot);
    // The sun paints over that.
    let sunny = open * smoothstep(-0.75, 0.95, dot(normal, h.sun.xyz));
    let tint = mix(vec3(1.0), h.sunlight.rgb, 0.4);
    light = mix(light, WARM * tint, min(sunny * 1.5, 1.0) * h.sunlight.w * h.more.z);
    light = mix(light, HOT * tint, clamp(sunny * 2.0 - 1.0, 0.0, 1.0) * h.sunlight.w * h.more.z);
    light += rim(dir, h.sun.xyz, edge) * h.sunlight.rgb * h.sunlight.w * h.more.z;
    // The others add their own colours.
    var bodies = array<vec3<f32>, 3>(normalize(h.planet.xyz), normalize(h.moon_a.xyz), normalize(h.moon_b.xyz));
    for (var n = 0; n < 3; n++) {
        let to = bodies[n];
        // Some of it soaks through to the other side. A cloud in front of a halo takes most of its colour from that.
        let soaked = 0.22 * (1.0 - 0.5 * foot);
        let near = 0.35 + 0.9 * max(1.0 - apart(dir, to) / 2.6, 0.0);
        let bright = open * smoothstep(-0.35, 1.0, dot(normal, to)) + soaked + rim(dir, to, edge);
        // Those below the horizon are behind the ocean.
        light += h.glows[n].rgb * bright * near * smoothstep(-0.35, 0.0, to.y);
    }
    light *= 1.0 - fold * vec3(0.08, 0.28, 0.20);
    // Fine strokes around each puff, as from a pencil.
    let turn = vec2(p.x * 0.8 + p.y * 0.6, p.y * 0.8 - p.x * 0.6);
    let strokes = noise(vec3(turn.x * 7.0, turn.y * 40.0 + seen.normal.x * 3.0, seed)) * 0.65
        + noise(vec3(turn * vec2(20.0, 85.0), seed + 9.0)) * 0.35;
    light *= 0.80 + 0.40 * strokes;

    // The end of the tail and the foot thin out.
    let thin = smoothstep(2.3, 1.3, p.x) * smoothstep(-0.34, -0.02, p.y + 0.16 * (strokes - 0.5));
    let solid = cover * thin * there;
    return vec4(light * solid, solid);
}

// Edges in front of a source light up.
fn rim(dir: vec3<f32>, to: vec3<f32>, edge: f32) -> f32 {
    return edge * edge * 0.9 * pow(max(dot(dir, to), 0.0), 6.0);
}

// The clouds in one direction: their light, and how much they hide of what is behind. `px` is the size of a pixel.
fn clouds(h: Heavens, dir: vec3<f32>, px: f32) -> vec4<f32> {
    // Where none can be, as far as height goes. A cloud of size 1 is up to this big, in radians.
    let most = 0.085 * h.painted_clouds.y;
    let high = asin(clamp(dir.y, -1.0, 1.0));
    if high < h.painted_clouds.z - 0.6 * most || high > h.painted_clouds.w + 2.0 * most { return vec4(0.0); }
    var sum = vec4(0.0);
    let many = i32(h.painted_clouds.x);
    for (var n = 0; n < many; n++) {
        let one = one_cloud(h, n, dir, many, px);
        sum = sum * (1.0 - one.a) + one;
    }
    return sum;
}
