// Draws the sky: a sun, a planet with rings, two moons, and the ocean far below, whose horizon is curved. All of it is
// worked out for each ray, so there are no meshes and no images. Where everything is and its colours come from
// `heavens.rs`.

import sdfengine::noise::{hash, noise};

struct Heavens {
    sun: vec4<f32>,
    planet: vec4<f32>,
    moon_a: vec4<f32>,
    moon_b: vec4<f32>,
    ring: vec4<f32>,
    zenith: vec4<f32>,
    middle: vec4<f32>,
    horizon: vec4<f32>,
    ocean: vec4<f32>,
    sunlight: vec4<f32>,
    above: vec4<f32>,
    below: vec4<f32>,
    beside: vec4<f32>,
    more: vec4<f32>,
}

// The radius of the planet we are on, in metres, and how high above its ocean a level's ground is. A real one is far
// bigger, but then nobody would see that it is round.
const HOME: f32 = 9000.0;
const ALTITUDE: f32 = 210.0;
// Where the rings begin, as a share of their outer radius.
const RING_INSIDE: f32 = 0.56;
// How much of everything the haze hides at the horizon.
const HAZE: f32 = 0.7;

// Five colours that go round and round, in soft steps: orange, mustard, teal, purple and magenta.
fn poster(x: f32) -> vec3<f32> {
    var colors = array<vec3<f32>, 6>(
        vec3(1.45, 0.220, 0.020),
        vec3(1.35, 0.620, 0.050),
        vec3(0.02, 0.400, 0.360),
        vec3(0.13, 0.018, 0.400),
        vec3(1.10, 0.030, 0.270),
        vec3(1.45, 0.220, 0.020),
    );
    let at = fract(x) * 5.0;
    let n = min(i32(at), 4);
    return mix(colors[n], colors[n + 1], smoothstep(0.62, 1.0, at - f32(n)));
}

// The empty sky without patterns. This is all that rough water mirrors.
fn plain_sky(h: Heavens, dir: vec3<f32>) -> vec3<f32> {
    let up = max(dir.y + 0.12, 0.0);
    var color = mix(h.horizon.rgb, h.middle.rgb, smoothstep(0.0, 0.42, up));
    color = mix(color, h.zenith.rgb, smoothstep(0.25, 1.0, up));
    // The sun lights up the air around it.
    let towards = max(dot(dir, h.sun.xyz), 0.0);
    let glow = pow(towards, 6.0) * 0.35 + pow(towards, 40.0) * 0.7;
    return color + h.sunlight.rgb * vec3(1.0, 0.55, 0.30) * glow * h.sunlight.w * smoothstep(-0.3, 0.05, h.sun.y);
}

// The sky with stripes that flow around the sun, clouds of colour and stars. `px` is the size of a pixel in radians.
fn empty_sky(h: Heavens, dir: vec3<f32>, px: f32) -> vec3<f32> {
    var color = plain_sky(h, dir);
    let t = h.more.y;
    let warp = noise(dir * 2.1 + vec3(0.0, t * 0.011, 0.0));
    let warp2 = noise(dir * 4.3 + vec3(warp * 2.0, 5.0, t * 0.017));
    let from_sun = acos(clamp(dot(dir, h.sun.xyz), -1.0, 1.0));

    // Rings around the sun, wider and more bent farther out.
    let field = sqrt(from_sun + 0.02) * 2.3 + (warp - 0.5) * 1.1 * from_sun + (warp2 - 0.5) * 0.35 * from_sun - t * 0.006;
    let stripes = poster(field);
    // They come and go in long arms across the sky.
    let arms = smoothstep(0.34, 0.66, noise(dir * vec3(1.3, 2.6, 1.3) + vec3(warp2, t * 0.008, 9.0)));
    let near = exp(-from_sun * 1.1);
    let level = dot(color, vec3(0.3, 0.5, 0.2));
    let share = h.more.z * clamp(0.16 + 0.62 * near + 0.42 * arms, 0.0, 0.85) * smoothstep(-0.10, 0.22, dir.y);
    color = mix(color, stripes * (0.10 + 1.15 * level), share);

    if h.more.w > 0.0 && dir.y > -0.2 {
        // One star at most in each cell of a grid around us.
        let q = dir * 90.0;
        let cell = floor(q);
        let random = hash(cell + 3.0);
        if random > 0.93 {
            let place = cell + 0.25 + 0.5 * vec3(hash(cell + 11.0), hash(cell + 23.0), hash(cell + 37.0));
            let size = max(px * 0.8, 0.0011);
            let off = length(normalize(place) - dir) / size;
            let twinkle = 0.7 + 0.3 * sin(t * (1.0 + 3.0 * hash(cell)) + random * 900.0);
            let tint = mix(vec3(1.0, 0.65, 0.45), vec3(0.6, 0.9, 1.0), hash(cell + 51.0));
            color += tint * exp(-off * off) * twinkle * h.more.w * 1.8 * min(0.0018 / size, 1.0) * smoothstep(-0.15, 0.1, dir.y);
        }
    }
    return color;
}

// How much of the sun a ball leaves for a point, from 0 to 1.
fn passes(p: vec3<f32>, sun: vec3<f32>, ball: vec4<f32>) -> f32 {
    let to = ball.xyz - p;
    let ahead = dot(to, sun);
    if ahead <= ball.w * 0.05 { return 1.0; }
    let aside = length(to - sun * ahead);
    // The sun is wide, so shadows have soft edges. Real ones would be softer still.
    let soft = 0.3 + ahead * 0.012;
    return smoothstep(ball.w - soft, ball.w + soft, aside);
}

// How solid the rings are at a point, given as a share of their outer radius.
fn ring_density(share: f32) -> f32 {
    if share < RING_INSIDE || share > 1.0 { return 0.0; }
    let edge = smoothstep(RING_INSIDE, RING_INSIDE + 0.03, share) * (1.0 - smoothstep(0.975, 1.0, share));
    let grooves = 0.72 + 0.28 * sin(share * 95.0) * sin(share * 41.0 + 1.0);
    // The widest gap, like Saturn's.
    let gap = 1.0 - 0.94 * smoothstep(0.80, 0.812, share) * (1.0 - smoothstep(0.838, 0.85, share));
    return edge * grooves * gap;
}

// How much sun gets to a point in space. `self_at` is the body that it is on, which doesn't count.
fn sunshine(h: Heavens, p: vec3<f32>, on: i32) -> f32 {
    let sun = h.sun.xyz;
    var light = passes(p, sun, vec4(0.0, 0.0, 0.0, h.more.x));
    if on != 0 { light *= passes(p, sun, h.planet); }
    if on != 1 { light *= passes(p, sun, h.moon_a); }
    if on != 2 { light *= passes(p, sun, h.moon_b); }
    if on != 3 {
        let slope = dot(sun, h.ring.xyz);
        let far = dot(h.planet.xyz - p, h.ring.xyz) / select(slope, 1e-4, abs(slope) < 1e-4);
        if far > 0.0 {
            light *= 1.0 - 0.75 * ring_density(distance(p + sun * far, h.planet.xyz) / h.ring.w);
        }
    }
    return light;
}

// Puts a lit ball in front of what is `behind` it.
fn ball(h: Heavens, dir: vec3<f32>, body: vec4<f32>, on: i32, px: f32, behind: vec3<f32>) -> vec3<f32> {
    let ahead = dot(dir, body.xyz);
    if ahead <= 0.0 { return behind; }
    let off = length(dir * ahead - body.xyz);
    let blur = px * ahead;
    if off > body.w + blur { return behind; }
    let deep = sqrt(max(body.w * body.w - off * off, 0.0));
    let p = dir * (ahead - deep);
    let normal = normalize(p - body.xyz);

    var color: vec3<f32>;
    if on == 0 {
        // Belts of clouds that flow along each other.
        let axis = h.ring.xyz;
        let height = dot(normal, axis);
        let turned = normal + cross(axis, normal) * 0.4 * sin(h.more.y * 0.01);
        let curls = noise(turned * vec3(5.0) + vec3(h.more.y * 0.02, 0.0, 0.0)) - 0.5;
        let belts = height * 1.5 + curls * 0.16 + 0.07 * sin(height * 23.0);
        color = poster(belts + 0.07) * (0.85 + 0.25 * sin(height * 61.0 + curls * 6.0));
    } else {
        // Seas and craters.
        let rough = noise(normal * 3.1 + f32(on) * 7.0) * 0.6 + noise(normal * 8.0) * 0.4;
        let pits = noise(normal * 17.0 + 3.0);
        let light = select(vec3(1.0, 0.42, 0.62), vec3(0.42, 1.0, 0.92), on == 1);
        let dark = select(vec3(0.42, 0.07, 0.40), vec3(0.06, 0.30, 0.46), on == 1);
        color = mix(dark, light, smoothstep(0.36, 0.60, rough)) * (0.75 + 0.5 * pits);
    }
    let sunny = smoothstep(-0.08, 0.9, dot(normal, h.sun.xyz)) * sunshine(h, p, on);
    // The night side is never black: some of our own sky's light is in front of it, and some of our light on it.
    let night = h.middle.rgb * 0.30 + color * 0.022;
    // Air around the big one.
    let rim = pow(1.0 - max(-dot(normal, dir), 0.0), 3.0) * select(0.10, 0.45, on == 0);
    // In our shadow there is a little red light left, as on a real moon.
    let red = vec3(0.16, 0.02, 0.015) * color * smoothstep(0.0, 0.5, dot(normal, h.sun.xyz));
    let lit = color * 1.55 * sunny + night + red + vec3(1.0, 0.5, 0.6) * rim * sunny;
    return mix(behind, lit, smoothstep(body.w + blur, body.w - blur, off));
}

// The rings: their light, and how much of it is in front of anything else.
fn rings(h: Heavens, dir: vec3<f32>, far: f32) -> vec4<f32> {
    let p = dir * far;
    let share = distance(p, h.planet.xyz) / h.ring.w;
    let density = ring_density(share);
    if far <= 0.0 || density <= 0.0 { return vec4(0.0); }
    let color = mix(poster(share * 3.1 + 0.55), vec3(1.0, 0.62, 0.34), 0.25);
    // Light comes through them from the other side.
    let through = 0.75 + 0.6 * pow(max(dot(dir, h.sun.xyz), 0.0), 8.0);
    let lit = color * (1.35 * through * sunshine(h, p, 3) + 0.03) + h.middle.rgb * 0.2;
    return vec4(lit, density * 0.92);
}

fn sun_disc(h: Heavens, dir: vec3<f32>, px: f32, behind: vec3<f32>) -> vec3<f32> {
    let off = acos(clamp(dot(dir, h.sun.xyz), -1.0, 1.0)) / h.sun.w;
    if off > 3.0 { return behind; }
    let soft = px / h.sun.w;
    let edge = smoothstep(1.0 + soft, 1.0 - soft, off);
    // Yellow on top and orange below, like on an old poster.
    let up = clamp((dir.y - h.sun.y) / h.sun.w * 0.5 + 0.5, 0.0, 1.0);
    let face = mix(vec3(3.2, 0.72, 0.10), vec3(4.2, 2.10, 0.32), smoothstep(0.1, 0.9, up));
    // The corona, which only shows well in an eclipse.
    let halo = exp(-max(off - 1.0, 0.0) * 3.2) * mix(1.5, 0.45, h.sunlight.w);
    return mix(behind + vec3(1.0, 0.42, 0.16) * halo, face, edge);
}

// The sun, the planet and the moons in front of an empty sky.
fn space(h: Heavens, dir: vec3<f32>, px: f32, base: vec3<f32>) -> vec3<f32> {
    var color = sun_disc(h, dir, px, base);
    let slope = dot(dir, h.ring.xyz);
    let far = dot(h.planet.xyz, h.ring.xyz) / select(slope, 1e-4, abs(slope) < 1e-4);
    let ring = rings(h, dir, far);
    // One half of the rings is behind the planet, and the other in front.
    let in_front = far < dot(dir, h.planet.xyz);
    if !in_front { color = mix(color, ring.rgb, ring.a); }
    var bodies = array<vec4<f32>, 3>(h.planet, h.moon_a, h.moon_b);
    for (var n = 0; n < 3; n++) {
        color = ball(h, dir, bodies[n], n, px, color);
        if n == 0 && in_front { color = mix(color, ring.rgb, ring.a); }
    }
    return color;
}

// All that can be seen from `eye`, in metres. `px` is the size of a pixel in radians.
fn heavens(h: Heavens, eye: vec3<f32>, dir: vec3<f32>, px: f32) -> vec3<f32> {
    let height = max(ALTITUDE + eye.y, 20.0);
    // Where the horizon is: the sine of the angle below level.
    let far = HOME + height;
    let edge = -sqrt(height * (2.0 * HOME + height)) / far;
    let is_sky = dir.y > edge;
    let b = -dir.y * far;
    let distance = b - sqrt(max(b * b - height * (2.0 * HOME + height), 0.0));
    let hit = dir * distance;
    var normal = normalize(hit + vec3(0.0, far, 0.0));
    let at = eye.xz + hit.xz;
    // Waves, as far as they are bigger than a pixel. Beyond that, they only make the water rougher.
    let grazing = max(-dot(dir, normal), 0.02);
    let pixel = distance * px / grazing;
    let t = h.more.y;
    var swell = vec2(0.0);
    var chop = vec2(0.0);
    if !is_sky {
        swell = vec2(
            noise(vec3(at * 0.011, t * 0.10)) - 0.5,
            noise(vec3(at.yx * 0.011 + 40.0, t * 0.10)) - 0.5) * (1.0 - smoothstep(12.0, 60.0, pixel));
        // Two layers across each other hide the grid that the random pattern is made on.
        let one = vec2(at.x * 0.8 + at.y * 0.6, at.y * 0.8 - at.x * 0.6) * 0.13;
        let two = vec2(at.x * 0.4 - at.y * 0.92, at.y * 0.4 + at.x * 0.92) * 0.29;
        chop = (vec2(noise(vec3(one, t * 0.5 + 7.0)), noise(vec3(one.yx + 90.0, t * 0.5))) * 0.6
            + vec2(noise(vec3(two, t * 0.8 + 3.0)), noise(vec3(two.yx + 50.0, t * 0.8))) * 0.4 - 0.5)
            * (1.0 - smoothstep(1.2, 7.0, pixel));
    }
    let bend = swell * 0.045 + chop * 0.17;
    normal = normalize(normal + vec3(bend.x, 0.0, bend.y));
    let facing = max(-dot(dir, normal), 0.0);
    let fresnel = 0.03 + 0.97 * pow(1.0 - facing, 5.0);
    var mirrored = reflect(dir, normal);
    mirrored.y = abs(mirrored.y);
    // The sun, the planet and the moons are mirrored in it too. Blurred, since most waves are too small to see.
    // One look at them is enough for each pixel, whether it shows them or the water.
    var empty: vec3<f32>;
    if is_sky { empty = empty_sky(h, dir, px); } else { empty = plain_sky(h, mirrored); }
    let sky = space(h, select(mirrored, dir, is_sky), select(0.035, px, is_sky), empty);
    // Haze over the water. Right at the horizon, the water has as much of it.
    if is_sky { return mix(sky, h.horizon.rgb, HAZE * exp(-(dir.y - edge) * 22.0)); }

    let streak = pow(max(dot(mirrored, h.sun.xyz), 0.0), 90.0) * h.sunlight.w;
    // Wide stripes of colour under the surface, as on top.
    let depths = poster(noise(vec3(at * 0.0011, t * 0.004)) * 2.2 + noise(vec3(at * 0.0043, 3.0)) * 0.35);
    let level = dot(h.ocean.rgb, vec3(0.3, 0.5, 0.2));
    let deep = mix(h.ocean.rgb, depths * level * 1.5, 0.40 * h.more.z);
    var water = mix(deep * (1.0 + 0.9 * chop.x + 0.4 * swell.x), sky, fresnel);
    water += h.sunlight.rgb * streak * 0.9 * smoothstep(-0.2, 0.05, h.sun.y);
    let haze = 1.0 - exp(-pow(distance / 1500.0, 3.0));
    return mix(water, h.horizon.rgb, HAZE * haze);
}

// The light that something matte gets from all of that, apart from the sun, if it faces this way.
fn soft_light(h: Heavens, normal: vec3<f32>) -> vec3<f32> {
    let level = normalize(vec3(h.sun.x, 0.0, h.sun.z) + vec3(1e-4, 0.0, 0.0));
    let beside = 0.5 + 0.5 * dot(normal, level);
    return mix(h.below.rgb, h.above.rgb, 0.5 + 0.5 * normal.y) + h.beside.rgb * beside * beside;
}
