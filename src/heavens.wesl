// Draws the sky: a sun, a planet with rings and two moons with their halos, and the ocean far below, whose horizon is curved. All of it is
// worked out for each ray, so there are no meshes nor images. The clouds are in `clouds.wesl` and `soft_clouds.wesl`. Where everything is and its colours come from
// `heavens.rs`.

import sdfengine::cloud_image::soft_clouds;
import sdfengine::clouds::clouds;
import sdfengine_bevy::noise::{hash, noise};
import sdfengine::now::{ALTITUDE, HOME, Heavens, apart};

// Where the rings begin, as a share of their outer radius.
const RING_INSIDE: f32 = 0.56;
// How many seconds ripples last, as in sky.rs.
const RIPPLES_LAST: f32 = 7.0;
// How much of everything the haze hides at the horizon.
const HAZE: f32 = 0.7;
// How much the layer of haze on the sea hides at most.
const LAYER: f32 = 0.55;

// The halo of the sun: sky blue, white near it, and how far it reaches. As in `heavens.rs`.
const SUN_REACH: f32 = 1.95;
// How rich the colours are. 1 leaves them as they are.
const RICH: f32 = 1.22;

// The shades of the ringed planet, the first moon and the second, from dark to light.
fn shade(on: i32, x: f32) -> vec3<f32> {
    var dark = array<vec3<f32>, 3>(vec3(0.004, 0.11, 0.050), vec3(0.20, 0.004, 0.020), vec3(0.008, 0.015, 0.26));
    var plain = array<vec3<f32>, 3>(vec3(0.030, 0.62, 0.090), vec3(1.00, 0.050, 0.030), vec3(0.030, 0.17, 1.10));
    var light = array<vec3<f32>, 3>(vec3(0.52, 1.25, 0.22), vec3(1.40, 0.40, 0.17), vec3(0.30, 0.72, 1.50));
    return mix(mix(dark[on], plain[on], smoothstep(0.0, 0.5, x)), light[on], smoothstep(0.5, 1.0, x));
}

// The halos in one direction on top of each other, on a nearly black sky. Their light adds up, so red and green make
// yellow. `bend` makes them reach farther here than there. This is all that rough water mirrors.
fn air(h: Heavens, dir: vec3<f32>, bend: vec3<f32>) -> vec3<f32> {
    var color = mix(h.empty_low.rgb, h.empty.rgb, smoothstep(0.0, 0.7, dir.y + 0.12));
    let near = max(1.0 - apart(dir, h.sun.xyz) / SUN_REACH, 0.0);
    let near2 = near * near;
    color += (h.sun_far.rgb * near2 + h.sun_near.rgb * near2 * near2 * near2 * near2) * h.sun_glow.x;
    var bodies = array<vec4<f32>, 3>(h.planet, h.moon_a, h.moon_b);
    for (var n = 0; n < 3; n++) {
        let off = apart(dir, normalize(bodies[n].xyz));
        let straight = max(1.0 - off / h.glows[n].w, 0.0);
        // Not beside its middle and not at its edge, which stays soft.
        let close = straight * clamp(1.0 - 2.4 * bend[n] * off * straight, 0.0, 1.5);
        color += h.glows[n].rgb * close * sqrt(close) * (0.55 + 0.45 * close * close);
    }
    // Halos on top of each other make grey sooner than one would like.
    let grey = dot(color, vec3(0.3, 0.5, 0.2));
    return max(grey + (color - grey) * RICH, vec3(0.0));
}

// The halos, which flow and swirl a little.
fn empty_sky(h: Heavens, dir: vec3<f32>) -> vec3<f32> {
    let t = h.more.y;
    let warp = noise(dir * 2.1 + vec3(0.0, t * 0.011, 0.0));
    let warp2 = noise(dir * 4.3 + vec3(warp * 2.0, 5.0, t * 0.017));
    let bend = vec3(warp - 0.5, warp2 - 0.5, 1.0 - warp - warp2) * vec3(0.45, 0.45, 0.35);
    return air(h, dir, bend);
}

// Puts stars in front of that. `px` is the size of a pixel in radians.
fn stars(h: Heavens, dir: vec3<f32>, px: f32, behind: vec3<f32>) -> vec3<f32> {
    let t = h.more.y;
    var color = behind;
    if dir.y > -0.2 {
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
            // Light around them outshines them.
            let dark = exp(-12.0 * dot(color, vec3(0.3, 0.5, 0.2)));
            color += tint * exp(-off * off) * twinkle * dark * 1.8 * min(0.0018 / size, 1.0) * smoothstep(-0.15, 0.1, dir.y);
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

// Puts a ball in front of what is `behind` it. Only what the sun shines on can be seen. The rest hides what is behind,
// but looks like the `empty` sky there, as our Moon does by day.
fn ball(h: Heavens, dir: vec3<f32>, body: vec4<f32>, on: i32, px: f32, behind: vec3<f32>, empty: vec3<f32>) -> vec3<f32> {
    let ahead = dot(dir, body.xyz);
    if ahead <= 0.0 { return behind; }
    let off = length(dir * ahead - body.xyz);
    let blur = px * ahead;
    if off > body.w + blur { return behind; }
    let deep = sqrt(max(body.w * body.w - off * off, 0.0));
    let p = dir * (ahead - deep);
    let normal = normalize(p - body.xyz);

    var pattern: f32;
    if on == 0 {
        // Belts of clouds that flow along each other.
        let axis = h.ring.xyz;
        let height = dot(normal, axis);
        let turned = normal + cross(axis, normal) * 0.4 * sin(h.more.y * 0.01);
        let curls = noise(turned * vec3(5.0) + vec3(h.more.y * 0.02, 0.0, 0.0)) - 0.5;
        let eddies = noise(turned * 11.0 + curls * 4.0) - 0.5;
        pattern = 0.46 + 0.36 * sin(height * 17.0 + curls * 4.5) + 0.16 * sin(height * 41.0 + eddies * 5.0) + 0.35 * eddies;
    } else {
        // Swirls, and a few craters.
        let q = normal * 2.6 + f32(on) * 7.0;
        let one = noise(q + h.more.y * 0.006);
        let two = noise(q * 1.7 + vec3(one * 3.0, 4.0, one * 2.0));
        pattern = 0.5 + 0.42 * sin(two * 11.0 + one * 5.0) + 0.45 * (noise(normal * 15.0 + 3.0) - 0.5);
    }
    let color = shade(on, clamp(0.38 + 0.50 * pattern, 0.0, 1.0));
    let facing = dot(normal, h.sun.xyz);
    let sunny = smoothstep(-0.02, 0.28, facing);
    let sunshine = sunshine(h, p, on);
    // In our shadow there is a little red light left, as on a real moon.
    let light = color * 1.6 * sunny * mix(vec3(0.16, 0.02, 0.015), vec3(1.0), sunshine);
    // The bright part hides most of the air in front of it, and the rest none.
    let lit = light + empty * (1.0 - 0.75 * sunny * sunshine);
    return mix(behind, lit, smoothstep(body.w + blur, body.w - blur, off));
}

// The rings: their light, and how much of it is in front of anything else.
fn rings(h: Heavens, dir: vec3<f32>, far: f32, empty: vec3<f32>) -> vec4<f32> {
    let p = dir * far;
    let share = distance(p, h.planet.xyz) / h.ring.w;
    let density = ring_density(share);
    if far <= 0.0 || density <= 0.0 { return vec4(0.0); }
    let color = shade(0, 0.5 + 0.38 * sin(share * 33.0) + 0.12 * sin(share * 71.0));
    // Light comes through them from the other side.
    let through = 0.75 + 0.6 * pow(max(dot(dir, h.sun.xyz), 0.0), 8.0);
    // The planet's shadow cuts a piece out of them. And when the sun is on the other side of them than we are, only
    // little of its light comes through.
    let height = dot(h.sun.xyz, h.ring.xyz) * -sign(dot(h.planet.xyz, h.ring.xyz));
    let sunny = sunshine(h, p, 3) * mix(0.30, 1.0, smoothstep(-0.06, 0.10, height));
    let lit = color * 2.3 * through * sunny + empty * (1.0 - 0.75 * sunny);
    return vec4(lit, density * 0.92 * smoothstep(0.0, 0.2, sunny));
}

// The glare around the sun.
fn glare(h: Heavens, dir: vec3<f32>) -> vec3<f32> {
    let out = max(apart(dir, h.sun.xyz) / h.sun.w - 1.0, 0.0);
    if out > 8.0 { return vec3(0.0); }
    return (exp(-out * 3.0) * 1.7 * vec3(1.0, 0.52, 0.16) + exp(-out * 0.7) * 0.85 * vec3(1.0, 0.66, 0.32))
        * mix(0.55, 1.0, h.sunlight.w) * smoothstep(8.0, 5.0, out);
}

fn sun_disc(h: Heavens, dir: vec3<f32>, px: f32, behind: vec3<f32>) -> vec3<f32> {
    let off = apart(dir, h.sun.xyz) / h.sun.w;
    if off > 1.5 { return behind; }
    let soft = px / h.sun.w;
    let edge = smoothstep(1.0 + soft, 1.0 - soft, off);
    let middle = sqrt(max(1.0 - off * off, 0.0));
    // The side of the ball that faces us, with swirls of orange and yellow that flow into each other.
    let normal = normalize((dir - h.sun.xyz * dot(dir, h.sun.xyz)) / h.sun.w - h.sun.xyz * middle);
    let t = h.more.y;
    let q = normal * 2.3 + vec3(0.0, t * 0.012, 0.0);
    let one = noise(q);
    let two = noise(q * 1.8 + vec3(one * 3.2, t * 0.02, one * 2.2));
    let fine = noise(normal * 9.0 + vec3(two * 4.0, t * 0.05, 0.0)) - 0.5;
    let pattern = clamp(0.5 + 0.36 * sin(two * 12.0 + one * 5.0) + 0.55 * fine, 0.0, 1.0);
    // So bright that little of the red is left to see. The rim is deeper orange.
    let orange = vec3(11.0, 0.50, 0.01);
    let yellow = vec3(20.0, 2.0, 0.14);
    let face = mix(orange, yellow, pattern * sqrt(pattern) * smoothstep(0.0, 0.6, middle));
    return mix(behind, face, edge);
}

// The sun, the planet and the moons in front of an empty sky.
// `empty` is that sky without its stars.
fn space(h: Heavens, dir: vec3<f32>, px: f32, base: vec3<f32>, air: vec3<f32>) -> vec3<f32> {
    let glare = glare(h, dir);
    let empty = air + glare;
    var color = sun_disc(h, dir, px, base + glare);
    let slope = dot(dir, h.ring.xyz);
    let far = dot(h.planet.xyz, h.ring.xyz) / select(slope, 1e-4, abs(slope) < 1e-4);
    let ring = rings(h, dir, far, empty);
    // One half of the rings is behind the planet, and the other in front.
    let in_front = far < dot(dir, h.planet.xyz);
    if !in_front { color = mix(color, ring.rgb, ring.a); }
    var bodies = array<vec4<f32>, 3>(h.planet, h.moon_a, h.moon_b);
    for (var n = 0; n < 3; n++) {
        color = ball(h, dir, bodies[n], n, px, color, empty);
        if n == 0 && in_front { color = mix(color, ring.rgb, ring.a); }
    }
    return color;
}

// How much brighter ripples make a point of the sea: a few rings around each place where something fell in, which grow
// and fade away. `pixel` is how much of the sea one covers, in metres.
fn ripples(h: Heavens, at: vec2<f32>, pixel: f32) -> f32 {
    var sum = 0.0;
    for (var n = 0; n < i32(h.more.w); n++) {
        let ripple = h.ripples[n];
        let age = ripple.z / RIPPLES_LAST;
        if age >= 1.0 { continue; }
        // The outermost ring is fast at first. The others follow at even distances.
        let reach = ripple.w + (10.0 + 2.5 * ripple.w) * sqrt(age);
        let gap = 1.5 + 0.35 * ripple.w + 2.0 * age;
        let behind = (reach - distance(at, ripple.xy)) / gap;
        if behind < -0.5 || behind > 3.5 { continue; }
        let off = abs(behind - clamp(round(behind), 0.0, 3.0));
        let line = 1.0 - smoothstep(0.0, max(0.28, pixel / gap), off);
        sum += line * (1.0 - 0.25 * max(behind, 0.0)) * (1.0 - age) * (1.0 - age);
    }
    return min(sum, 1.0);
}

// All that can be seen from `eye`, in metres. `cloud_map` is the image of the soft clouds, and `px` the size of a pixel
// in radians.
fn heavens(h: Heavens, cloud_map: texture_2d<f32>, cloud_sampler: sampler, eye: vec3<f32>, dir: vec3<f32>, px: f32) -> vec3<f32> {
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
    // The sun, the planet, the moons and the clouds are mirrored in it too. Blurred, since most waves are too small to see.
    // One look at them is enough for each pixel, whether it shows them or the water.
    var empty: vec3<f32>;
    var starry: vec3<f32>;
    if is_sky {
        empty = empty_sky(h, dir);
        starry = stars(h, dir, px, empty);
    } else {
        empty = air(h, mirrored, vec3(0.0));
        starry = empty;
    }
    let towards = select(mirrored, dir, is_sky);
    var sky = space(h, towards, select(0.035, px, is_sky), starry, empty);
    var cloud: vec4<f32>;
    if h.clouds.y > 0.5 {
        cloud = soft_clouds(h, cloud_map, cloud_sampler, towards);
    } else {
        cloud = clouds(h, towards, select(0.01, px, is_sky));
    }
    sky = sky * (1.0 - cloud.a) + cloud.rgb;
    let horizon = air(h, normalize(vec3(dir.x, edge, dir.z)), vec3(0.0));
    // A pale layer of haze lies on the sea. It is thinner in front of the water, so that the horizon stays a clear line.
    let pale = horizon * 1.35 + soft_light(h, vec3(0.0, 1.0, 0.0)) * 0.30;
    if is_sky {
        let hazy = mix(sky, horizon, HAZE * exp(-(dir.y - edge) * 22.0));
        return mix(hazy, pale, LAYER * exp(-pow((dir.y - edge) / 0.085, 1.5)));
    }

    let streak = pow(max(dot(mirrored, h.sun.xyz), 0.0), 90.0) * h.sunlight.w;
    // Darker and lighter depths, which take some of the colour from the sky above.
    let depths = noise(vec3(at * 0.0011, t * 0.004)) + noise(vec3(at * 0.0043, 3.0)) * 0.35;
    let deep = (h.ocean.rgb + max(h.soft[0].rgb + h.soft[2].rgb, vec3(0.0)) * 0.07) * (0.45 + 0.8 * depths);
    var water = mix(deep * (1.0 + 0.9 * chop.x + 0.4 * swell.x), sky, fresnel);
    water += h.sunlight.rgb * streak * 0.9 * smoothstep(-0.2, 0.05, h.sun.y);
    water += (soft_light(h, vec3(0.0, 1.0, 0.0)) * 0.9 + h.sunlight.rgb * h.sunlight.w * h.more.z * 0.25) * ripples(h, at, pixel);
    let haze = 1.0 - exp(-pow(distance / 1500.0, 3.0));
    let hazy = mix(water, horizon, HAZE * 0.8 * haze);
    return mix(hazy, pale, LAYER * 0.25 * exp((dir.y - edge) * 30.0));
}

// The light that something matte gets from all of that, apart from the sun, if it faces this way.
fn soft_light(h: Heavens, normal: vec3<f32>) -> vec3<f32> {
    let light = h.soft[0].rgb + h.soft[1].rgb * normal.x + h.soft[2].rgb * normal.y + h.soft[3].rgb * normal.z;
    return max(light, h.soft[0].rgb * 0.15);
}
