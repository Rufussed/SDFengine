// Raymarches one carved box. The box is exact, so rays start on its surface. Only rays that enter
// through a hole have to march, using the grid of distances to the carved walls.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::VertexOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::VertexOutput;

struct Piece {
    color: vec4<f32>,
    half_size: vec3<f32>,
    cell: f32,
    dims: vec3<f32>,
    sun: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> piece: Piece;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var grid: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var grid_sampler: sampler;

const MAX_STEPS: i32 = 64;
// Colour of freshly cut concrete.
const CUT_COLOR: vec3<f32> = vec3<f32>(0.75, 0.28, 0.10);

struct Hit {
    found: bool,
    t: f32,
    // True when the ray stopped on a carved wall and not on the outside of the box.
    carved: bool,
    face_normal: vec3<f32>,
}

// Positive in carved-out space, negative in solid. `p` is relative to the centre of the box.
fn distance_at(p: vec3<f32>) -> f32 {
    let node = (p + piece.half_size) / piece.cell;
    return textureSampleLevel(grid, grid_sampler, (node + 0.5) / piece.dims, 0.0).r;
}

fn trace(origin: vec3<f32>, dir: vec3<f32>, t_min: f32) -> Hit {
    var hit: Hit;
    hit.found = false;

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

    var t = max(enter, t_min);
    if distance_at(origin + dir * t) <= 0.0 {
        hit.found = true;
        hit.t = t;
        hit.face_normal = -sign(safe_dir) * step(vec3(enter), near);
        return hit;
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
            hit.found = true;
            hit.carved = true;
            hit.t = last_empty;
            return hit;
        }
        last_empty = t;
        t += max(d * 0.9, piece.cell * 0.1);
        if t >= exit {
            return hit;
        }
    }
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
    let sun = to_local_dir(m, piece.sun);
    let up = to_local_dir(m, vec3(0.0, 1.0, 0.0));
    var normal = hit.face_normal;
    var base = piece.color.rgb;
    var open = 1.0;
    var lit = 1.0;
    if hit.carved {
        normal = carved_normal(p);
        base = CUT_COLOR;
        // Narrow spaces are darker, and the rest of the piece can block the sun.
        open = clamp(0.35 + 0.25 * distance_at(p + normal * 2.0), 0.35, 1.0);
        if dot(normal, sun) > 0.0 && trace(p + normal * piece.cell * 0.5, sun, 0.0).found {
            lit = 0.0;
        }
    }
    let direct = max(dot(normal, sun), 0.0) * lit * vec3(0.95, 0.88, 0.75);
    let sky = mix(vec3(0.22, 0.20, 0.20), vec3(0.38, 0.45, 0.58), 0.5 + 0.5 * dot(normal, up));

    let clip = view.clip_from_world * vec4(eye + ray * hit.t, 1.0);
    var out: ColorOutput;
    out.color = vec4(base * (direct + sky * open), 1.0);
    out.depth = clip.z / clip.w;
    return out;
}
