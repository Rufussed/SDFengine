// Raymarches one carved box. The box is exact, so rays start on its surface. Only rays that enter
// through a hole have to march, using the grid of distances to the carved walls.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import sdfengine::sky::{HAZE, sky_uv, unpack_sky, to_screen};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::VertexOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::VertexOutput;

// The last part of the colour is 1 for mirror glass and 0 for a plain colour.
struct MirroredBox {
    centre: vec4<f32>,
    half_size: vec4<f32>,
    rotation: vec4<f32>,
    color: vec4<f32>,
}

// The hole of a rifle round: a cylinder that starts outside the surface, with a cone on its far end.
struct NarrowHole {
    start: vec4<f32>,
    dir: vec4<f32>,
}

struct Piece {
    color: vec4<f32>,
    half_size: vec3<f32>,
    cell: f32,
    tower_corner: vec3<f32>,
    mirrored_count: u32,
    dims: vec3<f32>,
    hole_count: u32,
    sun: vec3<f32>,
    // Radius, length, and length of the cone.
    hole_shape: vec3<f32>,
    mirrored: array<MirroredBox, 24>,
    holes: array<NarrowHole, 128>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> piece: Piece;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var grid: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var grid_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sky_sampler: sampler;

const MAX_STEPS: i32 = 64;
// Glass panels are 1 m wide and 2 m tall, in dark grey frames.
const PANEL: vec2<f32> = vec2<f32>(1.0, 2.0);
const FRAME_WIDTH: f32 = 0.09;
// Light coming off the ground.
const GROUND: vec3<f32> = vec3<f32>(0.170, 0.212, 0.128);
const FRAME_COLOR: vec3<f32> = vec3<f32>(0.035, 0.037, 0.042);

struct Hit {
    found: bool,
    t: f32,
    // True when the ray stopped on a carved wall and not on the outside of the box.
    carved: bool,
    // On the outside of the box, or in a narrow hole.
    normal: vec3<f32>,
    // How far the ray went through narrow holes, or negative if it didn't stop in one.
    hole_depth: f32,
}

// Positive in carved-out space, negative in solid. `p` is relative to the centre of the box.
fn distance_at(p: vec3<f32>) -> f32 {
    let node = (p + piece.half_size) / piece.cell;
    return textureSampleLevel(grid, grid_sampler, (node + 0.5) / piece.dims, 0.0).r;
}

// Where a ray first meets solid, going by the grid alone.
struct Wall {
    found: bool,
    t: f32,
    // The ray was in solid from the start.
    at_once: bool,
}

fn march(origin: vec3<f32>, dir: vec3<f32>, start: f32, exit: f32) -> Wall {
    var wall: Wall;
    wall.found = false;
    wall.t = start;
    var t = start;
    if distance_at(origin + dir * t) <= 0.0 {
        wall.found = true;
        wall.at_once = true;
        return wall;
    }
    var last_empty = t;
    for (var i = 0; i < MAX_STEPS; i++) {
        let d = distance_at(origin + dir * t);
        if d <= 0.0 {
            // Stepped into the wall, so close in on the surface.
            var solid = t;
            for (var j = 0; j < 5; j++) {
                let middle = 0.5 * (last_empty + solid);
                if distance_at(origin + dir * middle) <= 0.0 {
                    solid = middle;
                } else {
                    last_empty = middle;
                }
            }
            wall.found = true;
            wall.t = last_empty;
            return wall;
        }
        last_empty = t;
        t += max(d * 0.9, piece.cell * 0.1);
        if t >= exit {
            return wall;
        }
    }
    return wall;
}

// The way out of the narrow holes that a point is in. `t` is zero if it isn't in any.
struct WayOut {
    t: f32,
    normal: vec3<f32>,
}

// Shadow maps are too coarse to show narrow holes.
@if(PREPASS_PIPELINE)
fn leave_holes(p: vec3<f32>, dir: vec3<f32>) -> WayOut {
    return WayOut(0.0, vec3(0.0));
}

@if(!PREPASS_PIPELINE)
fn positive_or_far(t: f32) -> f32 {
    return select(1e6, t, t > 0.0);
}

@if(!PREPASS_PIPELINE)
fn leave_holes(p: vec3<f32>, dir: vec3<f32>) -> WayOut {
    var out = WayOut(0.0, vec3(0.0));
    // The holes were cut from the grid too, so it knows when there are none nearby. Every point in
    // a hole is within 0.87 m, the diagonal of a cell, of nodes that know their distance to it.
    if piece.hole_count == 0u || distance_at(p) < -1.8 * piece.cell {
        return out;
    }
    let radius = piece.hole_shape.x;
    let slope = radius / piece.hole_shape.z;
    for (var i = 0u; i < piece.hole_count; i++) {
        let axis = piece.holes[i].dir.xyz;
        let from_start = p - piece.holes[i].start.xyz;
        let along = dot(from_start, axis);
        let to_tip = piece.hole_shape.y - along;
        let side = from_start - axis * along;
        let side2 = dot(side, side);
        let width = min(radius, to_tip * slope);
        if along < 0.0 || width <= 0.0 || side2 >= width * width {
            continue;
        }

        // The hole is convex, so the ray leaves it through whichever surface it reaches first.
        let dir_along = dot(dir, axis);
        let dir_side = dir - axis * dir_along;
        let a = max(dot(dir_side, dir_side), 1e-9);
        let b = dot(side, dir_side);
        let cylinder = (-b + sqrt(max(b * b - a * (side2 - radius * radius), 0.0))) / a;
        let mouth = select(1e6, along / -dir_along, dir_along < -1e-6);

        let slope2 = slope * slope;
        var cone_a = a - slope2 * dir_along * dir_along;
        if abs(cone_a) < 1e-6 {
            cone_a = 1e-6;
        }
        let cone_b = b + slope2 * to_tip * dir_along;
        let cone_c = side2 - slope2 * to_tip * to_tip;
        // Every line through the inside of a cone meets its surface, so only rounding errors can
        // make this negative.
        let inner = sqrt(max(cone_b * cone_b - cone_a * cone_c, 0.0));
        // Written so that nearly equal numbers are never subtracted.
        let q = -(cone_b + select(-1.0, 1.0, cone_b >= 0.0) * inner);
        let cone = min(positive_or_far(q / cone_a), positive_or_far(cone_c / q));

        let t = min(cylinder, min(mouth, cone));
        if t > out.t {
            out.t = t;
            let outwards = normalize(side + dir_side * t + 1e-6);
            out.normal = -normalize(outwards + axis * select(0.0, slope, cone < cylinder));
        }
    }
    return out;
}

fn trace(origin: vec3<f32>, dir: vec3<f32>, t_min: f32) -> Hit {
    var hit: Hit;
    hit.found = false;
    hit.hole_depth = -1.0;

    // Avoid dividing by zero for rays that run along a face.
    let safe_dir = select(dir, vec3(1e-6), abs(dir) < vec3(1e-6));
    let t0 = (-piece.half_size - origin) / safe_dir;
    let t1 = (piece.half_size - origin) / safe_dir;
    let near = min(t0, t1);
    let far = max(t0, t1);
    let enter = max(near.x, max(near.y, near.z));
    let exit = min(far.x, min(far.y, far.z));
    if exit <= max(enter, t_min) {
        return hit;
    }

    // Where the grid is solid, the ray can still go on through narrow holes, and those can lead to
    // each other or to open space.
    hit.t = max(enter, t_min);
    hit.normal = -sign(safe_dir) * step(vec3(enter), near);
    for (var i = 0; i < 6; i++) {
        let wall = march(origin, dir, hit.t, exit);
        if !wall.found {
            return hit;
        }
        if !wall.at_once {
            // Where a node of the grid was removed there is a small bubble around a narrow hole.
            // Only a longer way through open space leads out of the hole.
            let gap = wall.t - hit.t;
            hit.hole_depth = select(-1.0, hit.hole_depth + gap, hit.hole_depth >= 0.0 && gap < piece.cell);
            hit.t = wall.t;
            hit.carved = true;
        }
        let way_out = leave_holes(origin + dir * hit.t, dir);
        if way_out.t <= 0.0 {
            break;
        }
        hit.t += way_out.t + 2e-4;
        hit.carved = true;
        hit.normal = way_out.normal;
        hit.hole_depth = max(hit.hole_depth, 0.0) + way_out.t;
        if hit.t >= exit {
            return hit;
        }
    }
    hit.found = true;
    return hit;
}

fn carved_normal(p: vec3<f32>) -> vec3<f32> {
    let e = vec2(piece.cell * 0.75, 0.0);
    return normalize(vec3(
        distance_at(p + e.xyy) - distance_at(p - e.xyy),
        distance_at(p + e.yxy) - distance_at(p - e.yxy),
        distance_at(p + e.yyx) - distance_at(p - e.yyx),
    ) + vec3(0.0, 1e-5, 0.0));
}

// Pieces are only ever moved and turned, never scaled, so distances match in both spaces.
fn to_local_dir(m: mat4x4<f32>, v: vec3<f32>) -> vec3<f32> {
    return vec3(dot(m[0].xyz, v), dot(m[1].xyz, v), dot(m[2].xyz, v));
}

@if(PREPASS_PIPELINE)
struct ShadowOutput {
    @builtin(frag_depth) depth: f32,
}

// Casts shadows with the holes in them.
@if(PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput) -> ShadowOutput {
    let m = mesh_functions::get_world_from_local(in.instance_index);
    // The sun's view is orthographic: every ray runs along its forward axis.
    let ray = -normalize(view.world_from_view[2].xyz);
    let origin = to_local_dir(m, in.world_position.xyz - m[3].xyz);
    let hit = trace(origin, to_local_dir(m, ray), -1e5);
    if !hit.found {
        discard;
    }
    let clip = view.clip_from_world * vec4(in.world_position.xyz + ray * hit.t, 1.0);
    var out: ShadowOutput;
    out.depth = clip.z / clip.w;
    return out;
}

@if(!PREPASS_PIPELINE)
struct ColorOutput {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

// Share of a pixel covered by lines of the given width, one per unit of x. `blur` is the size of
// the pixel on the surface, so distant lines fade to an even grey instead of flickering.
@if(!PREPASS_PIPELINE)
fn line_coverage(x: f32, width: f32, blur: f32) -> f32 {
    let size = max(blur, 1e-4);
    let a = x + 0.5 * width - 0.5 * size;
    let b = a + size;
    let covered = (floor(b) - floor(a)) * width + min(fract(b), width) - min(fract(a), width);
    return clamp(covered / size, 0.0, 1.0);
}

@if(!PREPASS_PIPELINE)
fn frame_coverage(at: vec2<f32>, blur: vec2<f32>) -> f32 {
    let x = line_coverage(at.x / PANEL.x, FRAME_WIDTH / PANEL.x, blur.x / PANEL.x);
    let y = line_coverage(at.y / PANEL.y, FRAME_WIDTH / PANEL.y, blur.y / PANEL.y);
    return 1.0 - (1.0 - x) * (1.0 - y);
}

// Position across and up a face of the box, whichever way the face points.
@if(!PREPASS_PIPELINE)
fn on_face(p: vec3<f32>, normal: vec3<f32>) -> vec2<f32> {
    let n = abs(normal);
    if n.y > 0.5 {
        return p.xz;
    }
    return select(p.xy, p.zy, n.x > 0.5);
}

@if(!PREPASS_PIPELINE)
fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

// Smooth random values between 0 and 1, changing over a distance of about 1.
@if(!PREPASS_PIPELINE)
fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2(0.0, 1.0);
    let low = mix(
        mix(hash(i), hash(i + e.yxx), u.x),
        mix(hash(i + e.xyx), hash(i + e.yyx), u.x),
        u.y,
    );
    let high = mix(
        mix(hash(i + e.xxy), hash(i + e.yxy), u.x),
        mix(hash(i + e.xyy), hash(i + e.yyy), u.x),
        u.y,
    );
    return mix(low, high, u.z);
}

@if(!PREPASS_PIPELINE)
fn rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

@if(!PREPASS_PIPELINE)
fn sky(dir: vec3<f32>) -> vec3<f32> {
    return unpack_sky(textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb, dir);
}

@if(!PREPASS_PIPELINE)
fn glass_tint(color: vec3<f32>) -> vec3<f32> {
    return mix(color, vec3(1.0), 0.3);
}

// What a mirror at `origin` shows in direction `dir`: another tower, the ground, or the sky.
@if(!PREPASS_PIPELINE)
fn surroundings(origin: vec3<f32>, dir: vec3<f32>, pixel: f32) -> vec3<f32> {
    var nearest = 1e6;
    var color = sky(dir);
    if dir.y < -1e-3 {
        nearest = origin.y / -dir.y;
        let haze = smoothstep(200.0, 900.0, nearest);
        color = mix(GROUND, HAZE, haze);
    }
    for (var i = 0u; i < piece.mirrored_count; i++) {
        let other = piece.mirrored[i];
        let back = vec4(-other.rotation.xyz, other.rotation.w);
        let o = rotate(back, origin - other.centre.xyz);
        let d = rotate(back, dir);
        let safe_d = select(d, vec3(1e-6), abs(d) < vec3(1e-6));
        let t0 = (-other.half_size.xyz - o) / safe_d;
        let t1 = (other.half_size.xyz - o) / safe_d;
        let near = min(t0, t1);
        let far = max(t0, t1);
        let enter = max(near.x, max(near.y, near.z));
        // A mirror never sees its own box: rays leaving it have already entered.
        if enter > 0.01 && enter < min(nearest, min(far.x, min(far.y, far.z))) {
            nearest = enter;
            let normal = -sign(safe_d) * step(vec3(enter), near);
            if other.color.a < 0.5 {
                let direct = max(dot(rotate(other.rotation, normal), piece.sun), 0.0);
                color = other.color.rgb * (0.45 + direct);
                continue;
            }
            let bounced = rotate(other.rotation, reflect(d, normal));
            let at = on_face(o + d * enter + other.half_size.xyz, normal);
            let frame = frame_coverage(at, vec2(enter * pixel));
            // One more bounce would cost too much, so assume it shows sky or ground.
            let glass = select(GROUND, sky(bounced), bounced.y > 0.0);
            color = mix(glass * glass_tint(other.color.rgb), FRAME_COLOR, frame);
        }
    }
    return color;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput) -> ColorOutput {
    let m = mesh_functions::get_world_from_local(in.instance_index);
    let eye = view.world_position;
    let ray = normalize(in.world_position.xyz - eye);
    let origin = to_local_dir(m, eye - m[3].xyz);
    let dir = to_local_dir(m, ray);
    let hit = trace(origin, dir, 0.0);
    if !hit.found {
        discard;
    }

    let p = origin + dir * hit.t;
    // Patterns are fixed to the original tower, so broken pieces keep theirs.
    let pattern = p + piece.half_size + piece.tower_corner;
    // Size of one pixel at a distance of 1 m.
    let pixel = 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    var color: vec3<f32>;
    if hit.carved {
        let in_hole = hit.hole_depth >= 0.0;
        var normal = hit.normal;
        if !in_hole {
            normal = carved_normal(p);
        }
        let sun = to_local_dir(m, piece.sun);
        let up = to_local_dir(m, vec3(0.0, 1.0, 0.0));
        // Narrow spaces are darker, and the rest of the piece can block the sun.
        var open = clamp(0.35 + 0.25 * distance_at(p + normal * 2.0), 0.35, 1.0);
        var clear = piece.cell * 0.5;
        if in_hole {
            open = mix(0.8, 0.12, smoothstep(0.0, 0.5, hit.hole_depth));
            clear = 0.004;
        }
        var direct = max(dot(normal, sun), 0.0);
        if direct > 0.0 && trace(p + normal * clear, sun, 0.0).found {
            direct = 0.0;
        }
        let grain = 0.6 * noise(pattern * 1.0) + 0.4 * noise(pattern * 3.0 + 17.0);
        let grey = vec3(mix(0.08, 0.75, smoothstep(0.2, 0.8, grain)));
        let ambient = mix(0.22, 0.45, 0.5 + 0.5 * dot(normal, up)) * open;
        color = grey * (direct * 0.9 + ambient);
    } else {
        let normal = hit.normal;
        let facing = max(-dot(dir, normal), 0.02);
        let at = on_face(pattern, normal);
        let slant = on_face(dir, normal) / facing;
        let blur = hit.t * pixel * sqrt(1.0 + slant * slant);
        // No two panels hang perfectly straight, which breaks up the reflections a little.
        let panel = vec3(floor(at / PANEL + 0.5 * FRAME_WIDTH / PANEL), dot(normal, vec3(1.0, 2.0, 3.0)));
        let tilt = vec3(hash(panel), hash(panel + 7.7), hash(panel + 13.3)) - 0.5;
        let steady = clamp(1.0 - blur.x, 0.0, 1.0);
        let mirrored = reflect(dir, normalize(normal + tilt * 0.012 * steady));
        let world_dir = (m * vec4(mirrored, 0.0)).xyz;
        let world_p = eye + ray * hit.t;
        // Glass is tinted seen straight on, and a clean mirror at a glancing angle.
        let glancing = pow(1.0 - facing, 5.0);
        let tint = mix(glass_tint(piece.color.rgb), vec3(1.0), glancing);
        let glass = surroundings(world_p, world_dir, pixel) * tint;
        color = mix(to_screen(glass), FRAME_COLOR, frame_coverage(at, blur));
    }

    let clip = view.clip_from_world * vec4(eye + ray * hit.t, 1.0);
    var out: ColorOutput;
    out.color = vec4(min(color, vec3(1.0)), 1.0);
    out.depth = clip.z / clip.w;
    return out;
}
