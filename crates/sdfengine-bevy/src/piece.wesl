// Raymarches one carved box. The box is exact, so rays start on its surface. Only rays that enter
// through a hole have to march, using the grid of distances to the carved walls.
//
// PLAIN is for undamaged pieces, where no ray has to march. It draws the near side of the box and
// leaves the depth alone, which lets the graphics card skip whatever is hidden behind other pieces.
//
// MODEL is for undamaged pieces too. It draws the mesh that the grid was made from, and needs no ray to find the
// surface. It is lit as the grid is, so that little changes when the first cut swaps one for the other.
//
// LOOSE is for the chunks that fly off when something breaks, and always comes with MODEL. One mesh holds many, in
// world space. All of it looks like the inside of the piece. Each corner has a rotation in place of a colour, and
// the point of the pattern that it shows in place of texture coordinates.
//
// OWN_LOOK is for pieces with a material that comes from a file.
//
// BURNT is for pieces that are on fire, or were. BURNT_WHOLE comes on top of that for leaves, which burn as a whole and
// have no texture that says where. How far each has burnt is in its tag, see `leaf_tag` in render.rs.
//
// OUTSIDE_FLAT lights each cell of the grid as if its surface were flat. OUTSIDE_FACETED draws flat triangles
// instead of a smooth surface. Both are for the surface that a piece had at first. INSIDE_FLAT and INSIDE_FACETED
// do the same where it was cut or broken. None of them is ever on together with PLAIN. With MODEL they only
// decide how the surface is lit.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
@if(BURNT && !PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::globals;
import sdfengine_bevy::sky::{sky_uv, soft_uv, to_screen};
import sdfengine_bevy::haze::under_water;
import sdfengine_bevy::noise::{hash, noise};
import sdfengine_bevy::surface::{Surface, sample_surface, reflected};
@if(!PREPASS_PIPELINE)
import sdfengine_bevy::light::{USUAL, highlight, lamps_at, sun_color, to_sun};


@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::VertexOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::VertexOutput;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::shadows::fetch_directional_shadow;

// The last part of the colour is 1 for mirror glass and 0 for a plain colour.
struct MirroredBox {
    centre: vec4<f32>,
    half_size: vec4<f32>,
    rotation: vec4<f32>,
    color: vec4<f32>,
}

// See `MirroredGround` in render.rs.
struct MirroredGround {
    // With the height of the top as the last part.
    color: vec4<f32>,
    sides: array<vec4<f32>, 8>,
    count: u32,
}

// See `Mirrors` in render.rs.
struct MirroredBoxes {
    count: u32,
    boxes: array<MirroredBox, 24>,
    ground: MirroredGround,
}

struct Piece {
    // As above, except that the plain colour is that of concrete. With 0.25 as the last part it is
    // plain all over.
    color: vec4<f32>,
    half_size: vec3<f32>,
    cell: f32,
    tower_corner: vec3<f32>,
    // 1 if it can show the mirrored boxes, and 0 if it only ever shows sky and ground.
    mirrors: u32,
    dims: vec3<f32>,
    // Radii of a round tower, outside and inside, and the height of its floor. Zero if it isn't round.
    // For stone blocks, the size they were cut to.
    tube: vec3<f32>,
    // The colour where it is cut or broken, with the last part as above. Negative there if that is up
    // to the outside.
    inside: vec4<f32>,
    // The grid that `skin` holds. Zero if there is none.
    skin_dims: vec3<f32>,
    skin_corner: vec3<f32>,
    // The direction out of the building for a pane of glass, along its own axes. Zero for anything else.
    outward: vec3<f32>,
    // The material from the file for the outside and for the inside, if that is what they look like.
    outside: Surface,
    within: Surface,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> piece: Piece;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var grid: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var grid_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sky_sampler: sampler;
// The grid as it was before anything broke, to tell the original outside from what a cut laid open.
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var skin: texture_3d<f32>;

// What all mirrors show, which is the same for every piece. 6 and 7 are in surface.wesl.
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var<storage, read> mirrored_boxes: MirroredBoxes;

// What a fire did to it. See `burnt_at`.
@if(BURNT && !BURNT_WHOLE)
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var burn: texture_3d<f32>;

// Rays that run along a wall take many short steps. Few others take more than 20.
const MAX_STEPS: i32 = 128;
// The shortest step, in cells. Nothing in a grid is so thin that this skips a visible part of it.
const LEAST_STEP: f32 = 0.25;
// Glass panels are 1 m wide and 2 m tall, in dark grey frames.
const PANEL: vec2<f32> = vec2<f32>(1.0, 2.0);
const FRAME_WIDTH: f32 = 0.09;
// The share of the light that glass mirrors when seen straight on, and how much of the rest it stops per
// metre. A wall of 1 m is easy to see through, and a tower of 15 m or more is as good as a mirror.
// Panes mirror more on the outside of their building, so that it shines and the view out stays clear.
const MIRROR: f32 = 0.18;
const MIRROR_OUTSIDE: f32 = 0.3;
const MURK: f32 = 0.2;
// Light coming off the ground, for what mirrors it, while the sun is high.
const GROUND: vec3<f32> = vec3<f32>(0.170, 0.212, 0.128);
// Concrete is cast in panels of this size, in metres, with four small holes in each.
const CAST: vec2<f32> = vec2<f32>(5.0, 2.5);
const JOINT_WIDTH: f32 = 0.05;
// Wooden planks are this wide, in metres. The iron bands across start at the first height, and there is one
// every so many metres after that.
const PLANK: f32 = 0.3;
const BANDS: vec2<f32> = vec2<f32>(0.9, 2.2);
const BAND_WIDTH: f32 = 0.18;
// Iron plates are this big, in metres, with a strap over every joint. The rivets on those are this far apart,
// and have this radius.
const PLATES: vec2<f32> = vec2<f32>(1.2, 1.5);
const STRAP_WIDTH: f32 = 0.2;
const RIVETS: f32 = 0.3;
const RIVET: f32 = 0.05;
const FRAME_COLOR: vec3<f32> = vec3<f32>(0.035, 0.037, 0.042);

struct Hit {
    found: bool,
    t: f32,
    // True when the ray stopped on a carved wall and not on the outside of the box.
    carved: bool,
    face_normal: vec3<f32>,
}

// Positive in carved-out space, negative in solid. `p` is relative to the centre of the box.
fn distance_at(p: vec3<f32>) -> f32 {
    @if(OUTSIDE_FACETED && INSIDE_FACETED) {
        return faceted_at(p).w;
    }
    @if(OUTSIDE_FACETED || INSIDE_FACETED) {
        var share = inside_share(p);
        @if(OUTSIDE_FACETED) {
            share = 1.0 - share;
        }
        if share > 0.0 {
            return mix(smooth_at(p), faceted_at(p).w, share);
        }
    }
    return smooth_at(p);
}

fn smooth_at(p: vec3<f32>) -> f32 {
    return smooth_value(grid, piece.dims, (p + piece.half_size) / piece.cell);
}

@if(OUTSIDE_FACETED || INSIDE_FACETED)
fn faceted_at(p: vec3<f32>) -> vec4<f32> {
    return faceted(grid, piece.dims, (p + piece.half_size) / piece.cell, round(piece.tower_corner / piece.cell));
}

fn smooth_value(values: texture_3d<f32>, dims: vec3<f32>, node: vec3<f32>) -> f32 {
    return textureSampleLevel(values, grid_sampler, (node + 0.5) / dims, 0.0).r;
}

// How much the surface near a point looks like the inside, from 0 on the outside that the piece had at first to 1
// where a cut laid it open. It changes over half a cell around the edge of a hole, because a sudden change
// would leave tiny steps there. The sides of the box are outside too, but those are drawn exactly, so
// nobody asks.
fn inside_share(p: vec3<f32>) -> f32 {
    if piece.skin_dims.x == 0.0 {
        return 1.0;
    }
    let depth = -skin_at(p + piece.half_size + piece.tower_corner) / piece.cell;
    return clamp((depth - 0.05) / 0.5, 0.0, 1.0);
}

// Whether a point of the surface was on the outside from the start. That takes a point in the tower that the
// piece is from. The surface that is left of the old outside is still where the old grid says.
fn on_skin(pattern: vec3<f32>) -> bool {
    return piece.skin_dims.x > 0.0 && skin_at(pattern) > -0.12 * piece.cell;
}

fn skin_at(pattern: vec3<f32>) -> f32 {
    let node = (pattern - piece.skin_corner) / piece.cell;
    @if(OUTSIDE_FACETED) {
        return faceted(skin, piece.skin_dims, node, round(piece.skin_corner / piece.cell)).w;
    }
    @if(!OUTSIDE_FACETED) {
        return smooth_value(skin, piece.skin_dims, node);
    }
}

// The value of a grid at a point between its nodes, as the last part, and before that which way it grows.
// Every cell is cut into six tetrahedra. The value changes evenly within each, so the surface through it is flat,
// and it meets that of its neighbours without gaps. `corner` is where the grid starts in that of the whole
// tower, so that a piece keeps its triangles when it breaks off.
@if(OUTSIDE_FACETED || INSIDE_FACETED)
fn faceted(values: texture_3d<f32>, dims: vec3<f32>, node: vec3<f32>, corner: vec3<f32>) -> vec4<f32> {
    let cell = cell_of(node, dims);
    // Start from the corner of the cell where all numbers are even. That mirrors the cut from cell to cell, or
    // all the triangles would lean the same way.
    let odd = abs(cell + corner - 2.0 * floor((cell + corner) * 0.5));
    let even = cell + odd;
    let way = 1.0 - 2.0 * odd;
    let f = clamp(abs(node - even), vec3(0.0), vec3(1.0));
    // Then go along the axes to the opposite corner of the cell, the longest way first.
    let x_first = f.x >= f.y && f.x >= f.z;
    let first = select(select(vec3(0.0, 0.0, 1.0), vec3(0.0, 1.0, 0.0), f.y >= f.z), vec3(1.0, 0.0, 0.0), x_first);
    let z_last = f.z <= f.x && f.z <= f.y;
    let last = select(select(vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0), f.y <= f.x), vec3(0.0, 0.0, 1.0), z_last);
    let a = node_value(values, even);
    let b = node_value(values, even + way * first);
    let c = node_value(values, even + way * (1.0 - last));
    let d = node_value(values, even + way);
    let growth = first * (b - a) + (1.0 - first - last) * (c - b) + last * (d - c);
    return vec4(growth * way, a + dot(growth, f));
}

// The lowest corner of the cell around a point. Points on the far sides belong to the last cell, not to one
// past the end of the grid.
fn cell_of(node: vec3<f32>, dims: vec3<f32>) -> vec3<f32> {
    return clamp(floor(node), vec3(0.0), max(dims - 2.0, vec3(0.0)));
}

@if(OUTSIDE_FACETED || INSIDE_FACETED)
fn node_value(values: texture_3d<f32>, node: vec3<f32>) -> f32 {
    let last = vec3<i32>(textureDimensions(values)) - 1;
    return textureLoad(values, clamp(vec3<i32>(round(node)), vec3(0), last), 0).r;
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
    @if(PLAIN) {
        // The only openings are filled by other pieces, so what is behind them doesn't matter.
        hit.found = distance_at(origin + dir * t) <= 0.0;
        hit.t = t;
        hit.face_normal = -sign(safe_dir) * step(vec3(enter), near);
        return hit;
    }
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
        if t >= exit {
            return hit;
        }
        last_empty = t;
        // Look at the very end too, because the wall can begin just before it.
        t = min(t + max(d * 0.9, piece.cell * LEAST_STEP), exit);
    }
    // Out of steps. If that is right beside a wall, showing it is better than a gap in it.
    if distance_at(origin + dir * t) < piece.cell {
        hit.found = true;
        hit.carved = true;
        hit.t = t;
    }
    return hit;
}

// How deep the solid material is straight below a point of the surface, in metres. Measured straight in
// and not along the ray, so that solid blocks don't fade out towards their edges.
@if(!PREPASS_PIPELINE)
fn depth_below(p: vec3<f32>, normal: vec3<f32>) -> f32 {
    // To where the box ends.
    let inwards = select(-normal, vec3(-1e-6), abs(normal) < vec3(1e-6));
    let ends = (sign(inwards) * piece.half_size - p) / inwards;
    let most = max(min(ends.x, min(ends.y, ends.z)), 0.0);
    @if(PLAIN) {
        return most;
    }
    // Just past the surface.
    var depth = piece.cell * 0.5;
    for (var i = 0; i < 24; i++) {
        // Nothing shows through 25 m of glass anyway.
        if depth >= min(most, 25.0) {
            return most;
        }
        let d = distance_at(p - normal * depth);
        if d >= 0.0 {
            break;
        }
        depth += max(-d * 0.9, piece.cell * 0.25);
    }
    return depth;
}

// The way out of the material at a carved point, for lighting it.
fn carved_normal(p: vec3<f32>) -> vec3<f32> {
    @if(OUTSIDE_FACETED || INSIDE_FACETED || OUTSIDE_FLAT || INSIDE_FLAT) {
        let share = inside_share(p);
        var normal = vec3(0.0);
        if share < 1.0 {
            normal += (1.0 - share) * outside_normal(p);
        }
        if share > 0.0 {
            normal += share * inside_normal(p);
        }
        return normalize(normal + vec3(0.0, 1e-5, 0.0));
    }
    return rounded_normal(p);
}

fn outside_normal(p: vec3<f32>) -> vec3<f32> {
    @if(OUTSIDE_FACETED) {
        return triangle_normal(p);
    }
    @if(OUTSIDE_FLAT) {
        return cell_normal(p);
    }
    return rounded_normal(p);
}

fn inside_normal(p: vec3<f32>) -> vec3<f32> {
    @if(INSIDE_FACETED) {
        return triangle_normal(p);
    }
    @if(INSIDE_FLAT) {
        return cell_normal(p);
    }
    return rounded_normal(p);
}

// That of the flat triangle that a point is on.
@if(OUTSIDE_FACETED || INSIDE_FACETED)
fn triangle_normal(p: vec3<f32>) -> vec3<f32> {
    let growth = faceted_at(p).xyz;
    if dot(growth, growth) > 1e-6 {
        return normalize(growth);
    }
    return rounded_normal(p);
}

// That of the middle of the cell, all over the cell.
@if(OUTSIDE_FLAT || INSIDE_FLAT)
fn cell_normal(p: vec3<f32>) -> vec3<f32> {
    let node = (p + piece.half_size) / piece.cell;
    let middle = (cell_of(node, piece.dims) + 0.5) * piece.cell - piece.half_size;
    let growth = growth_at(middle, 0.5 * piece.cell);
    // Next to nothing if there is a wall in there that is thinner than the cell.
    if length(growth) > 0.2 * piece.cell {
        return normalize(growth);
    }
    return rounded_normal(p);
}

// Which way the distance grows around a point.
fn growth_at(p: vec3<f32>, reach: f32) -> vec3<f32> {
    let e = vec2(reach, 0.0);
    return vec3(
        smooth_at(p + e.xyy) - smooth_at(p - e.xyy),
        smooth_at(p + e.yxy) - smooth_at(p - e.yxy),
        smooth_at(p + e.yyx) - smooth_at(p - e.yyx),
    );
}

fn rounded_normal(p: vec3<f32>) -> vec3<f32> {
    return normalize(growth_at(p, piece.cell * 0.75) + vec3(0.0, 1e-5, 0.0));
}

// Debris that fades is drawn smaller than its grid, by the same factor along all axes. This is that factor,
// and 1 for everything else. Distances within the piece are those of the grid, so in the world they are
// this many times as long.
fn scale_of(m: mat4x4<f32>) -> f32 {
    return length(m[0].xyz);
}

// The same matrix without the scale.
fn unscaled(m: mat4x4<f32>) -> mat4x4<f32> {
    let scale = scale_of(m);
    return mat4x4(m[0] / scale, m[1] / scale, m[2] / scale, m[3]);
}

// Turns a direction into the piece's own space. `m` must not have a scale.
fn to_local_dir(m: mat4x4<f32>, v: vec3<f32>) -> vec3<f32> {
    return vec3(dot(m[0].xyz, v), dot(m[1].xyz, v), dot(m[2].xyz, v));
}

// Where the sun's light stops, as seen by the sun.
//
// A tower often starts far in front of what a shadow map covers. Graphics chips that can't draw such things
// set UNCLIPPED_DEPTH_ORTHO_EMULATION: the mesh is flattened there, and its real depth has to be written here.
@if(PREPASS_PIPELINE && (UNCLIPPED_DEPTH_ORTHO_EMULATION || (!PLAIN && !MODEL)))
struct ShadowOutput {
    @builtin(frag_depth) depth: f32,
}

@if(PREPASS_PIPELINE && PLAIN)
// Lets the light through where there is nothing on the side of the box that faces the sun.
fn skip_openings(in: VertexOutput) {
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    let scale = scale_of(world_from_local);
    let m = unscaled(world_from_local);
    let p = to_local_dir(m, in.world_position.xyz - m[3].xyz) / scale;
    if distance_at(p) > 0.0 {
        discard;
    }
}

@if(PREPASS_PIPELINE && PLAIN && !UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: VertexOutput) {
    skip_openings(in);
}

@if(PREPASS_PIPELINE && PLAIN && UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: VertexOutput) -> ShadowOutput {
    skip_openings(in);
    return ShadowOutput(in.unclipped_depth);
}

@if(PREPASS_PIPELINE && MODEL && !UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: VertexOutput) {
}

@if(PREPASS_PIPELINE && MODEL && UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: VertexOutput) -> ShadowOutput {
    return ShadowOutput(in.unclipped_depth);
}

// Casts shadows with the holes in them.
@if(PREPASS_PIPELINE && !PLAIN && !MODEL)
@fragment
fn fragment(in: VertexOutput) -> ShadowOutput {
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    let scale = scale_of(world_from_local);
    let m = unscaled(world_from_local);
    // The sun's view is orthographic: every ray runs along its forward axis. Those of a lamp start where it is.
    let is_sun = view.clip_from_view[3][3] == 1.0;
    let lamp = view.world_from_view[3].xyz;
    let ray = select(normalize(in.world_position.xyz - lamp), -normalize(view.world_from_view[2].xyz), is_sun);
    let start = select(lamp, in.world_position.xyz, is_sun);
    let origin = to_local_dir(m, start - m[3].xyz) / scale;
    let hit = trace(origin, to_local_dir(m, ray), select(0.0, -1e5, is_sun));
    if !hit.found {
        discard;
    }
    let clip = view.clip_from_world * vec4(start + ray * hit.t * scale, 1.0);
    var out: ShadowOutput;
    out.depth = clip.z / clip.w;
    return out;
}

@if(!PREPASS_PIPELINE)
struct ColorOutput {
    @location(0) color: vec4<f32>,
    @if(!PLAIN && !MODEL) @builtin(frag_depth) depth: f32,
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
fn rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

@if(!PREPASS_PIPELINE)
fn sky(dir: vec3<f32>) -> vec3<f32> {
    return textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb;
}

// Light coming off the ground right now.
@if(!PREPASS_PIPELINE)
fn ground() -> vec3<f32> {
    let up = vec3(0.0, 1.0, 0.0);
    return GROUND * (ambient_light(up) + sun_color(vec3(1.0)) * max(to_sun().y, 0.0)) * 1.4;
}

@if(!PREPASS_PIPELINE)
fn glass_tint(color: vec3<f32>) -> vec3<f32> {
    return mix(color, vec3(1.0), 0.3);
}

// How far the ground is from a mirror at `origin` in direction `dir`, or a very long way if it isn't there.
@if(!PREPASS_PIPELINE)
fn to_ground(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    let away = (origin.y - mirrored_boxes.ground.color.a) / max(-dir.y, 1e-3);
    if dir.y > -1e-3 || away < 0.0 || mirrored_boxes.ground.count == 0u {
        return 1e6;
    }
    let at = origin.xz + dir.xz * away;
    for (var i = 0u; i < mirrored_boxes.ground.count; i++) {
        let side = mirrored_boxes.ground.sides[i];
        if dot(side.xy, at) > side.z {
            return 1e6;
        }
    }
    return away;
}

// What a mirror at `origin` shows in direction `dir`: another tower, the ground, or the sky.
@if(!PREPASS_PIPELINE)
fn surroundings(origin: vec3<f32>, dir: vec3<f32>, pixel: f32) -> vec3<f32> {
    var nearest = to_ground(origin, dir);
    var color = sky(dir);
    if nearest < 1e6 {
        // In the open, as shadows would cost too much here.
        let light = ambient_light(vec3(0.0, 1.0, 0.0)) + sun_color(vec3(1.0, 0.95, 0.85)) * max(to_sun().y, 0.0) * 1.5;
        color = mirrored_boxes.ground.color.rgb * light;
    }
    for (var i = 0u; i < mirrored_boxes.count * piece.mirrors; i++) {
        let other = mirrored_boxes.boxes[i];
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
                let direct = max(dot(rotate(other.rotation, normal), to_sun()), 0.0);
                color = other.color.rgb * (ambient_light(rotate(other.rotation, normal)) + direct * sun_color(vec3(1.0)));
                continue;
            }
            let bounced = rotate(other.rotation, reflect(d, normal));
            let at = on_face(o + d * enter + other.half_size.xyz, normal);
            let frame = frame_coverage(at, vec2(enter * pixel));
            // One more bounce would cost too much, so assume it shows sky or ground.
            let glass = select(ground(), sky(bounced), bounced.y > 0.0);
            color = mix(glass * glass_tint(other.color.rgb), FRAME_COLOR, frame);
        }
    }
    return color;
}

// Where a point on the original surface of a round tower lies when that is rolled out flat, with 1
// as the last part, or 0 there if the surface was cut later.
@if(!PREPASS_PIPELINE)
fn on_tube(pattern: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let from_axis = pattern.xz - piece.tube.x;
    let radius = length(from_axis);
    let near = vec3(abs(radius - piece.tube.x), abs(radius - piece.tube.y), abs(pattern.y - piece.tube.z));
    let upright = abs(normal.y) < 0.3;
    if piece.tube.x > 0.0 && upright && min(near.x, near.y) < 0.12 {
        return vec3(atan2(from_axis.y, from_axis.x) * piece.tube.x, pattern.y, 1.0);
    }
    if piece.tube.x > 0.0 && normal.y > 0.7 && near.z < 0.12 {
        return vec3(pattern.xz, 1.0);
    }
    return vec3(0.0);
}

// How deep a point was below the edges of the original outside. Zero if there is no skin.
@if(!PREPASS_PIPELINE)
fn in_skin(pattern: vec3<f32>) -> f32 {
    if piece.skin_dims.x == 0.0 {
        return 0.0;
    }
    return -skin_at(pattern);
}

// Whether a carved point of a sheet of glass is as good as on a side of its box, facing out. Glass that is
// squeezed out of a wall loses a centimetre from a whole side, which would look broken all over.
@if(!PREPASS_PIPELINE)
fn barely_scraped(p: vec3<f32>) -> bool {
    let to_side = piece.half_size - abs(p);
    if min(to_side.x, min(to_side.y, to_side.z)) > 0.03 {
        return false;
    }
    let out = step(to_side, vec3(0.03)) * sign(p);
    let facing_out = out * rounded_normal(p);
    return max(facing_out.x, max(facing_out.y, facing_out.z)) > 0.98;
}

// Concrete as it was cast, or broken. `blur` is the size of the pixel on the surface.
@if(!PREPASS_PIPELINE)
fn concrete(color: vec3<f32>, pattern: vec3<f32>, normal: vec3<f32>, broken: bool, blur: f32) -> vec3<f32> {
    // Stains, and streaks where rain ran down.
    let stains = noise(pattern * 0.13) * 0.6 + noise(pattern * 0.6 + 31.0) * 0.4;
    let streaks = noise(pattern * vec3(1.3, 0.05, 1.3) + 7.0);
    // Fine grain would only flicker far away.
    let near = clamp(1.0 - blur * 2.5, 0.0, 1.0);
    let grain = mix(0.5, noise(pattern * 5.0) * 0.6 + noise(pattern * 13.0) * 0.4, near);
    var shade = 0.72 + 0.28 * stains + 0.12 * (streaks - 0.5);
    let rolled = on_tube(pattern, normal);
    if broken && rolled.z == 0.0 {
        shade *= 0.62 + 0.7 * grain;
    } else {
        shade *= 0.93 + 0.14 * grain;
        if piece.skin_dims.x > 0.0 && piece.tube.x == 0.0 && max(abs(normal.x), max(abs(normal.y), abs(normal.z))) < 0.999 {
            // Curved concrete was cast in one go.
            return color * shade;
        }
        let at = select(on_face(pattern, normal), rolled.xy, rolled.z > 0.0);
        let joint_x = line_coverage(at.x / CAST.x, JOINT_WIDTH / CAST.x, blur / CAST.x);
        let joint_y = line_coverage(at.y / CAST.y, JOINT_WIDTH / CAST.y, blur / CAST.y);
        shade *= 1.0 - 0.4 * max(joint_x, joint_y);
        let from_hole = abs(fract(at / CAST) - 0.5) * CAST - CAST * 0.3;
        shade *= 1.0 - 0.5 * near * (1.0 - smoothstep(0.05, 0.05 + blur + 0.02, length(from_hole)));
    }
    return color * shade;
}

// A block of cut stone with worn edges, or stone where it broke. An alpha of 0.05 stands for it.
@if(!PREPASS_PIPELINE)
fn stone(color: vec3<f32>, pattern: vec3<f32>, normal: vec3<f32>, broken: bool, blur: f32) -> vec3<f32> {
    // Blocks of the same shade look the same, so at least the shades differ.
    let p = pattern + floor(piece.color.r * 1000.0) * 1.7;
    let near = clamp(1.0 - blur * 2.5, 0.0, 1.0);
    let grain = mix(0.5, noise(p * 6.0) * 0.6 + noise(p * 17.0) * 0.4, near);
    let patches = noise(p * 0.7) * 0.6 + noise(p * 2.1 + 31.0) * 0.4;
    if broken && piece.inside.a >= 0.0 {
        // Its colour was chosen for it.
        return color * (0.7 + 0.6 * grain);
    }
    let is_mesh = piece.skin_dims.x > 0.0;
    if piece.tube.x == 0.0 && !is_mesh {
        // A trebuchet stone, which is rough all over.
        return color * (0.6 + 0.8 * grain);
    }
    if broken {
        // Fresh stone is paler and has no stains.
        return mix(color, vec3(0.62, 0.59, 0.54), 0.45) * (0.7 + 0.6 * grain);
    }
    let shade = (0.68 + 0.4 * patches) * (0.8 + 0.4 * grain);
    if is_mesh {
        // Its edges have a shape of their own.
        return color * shade;
    }
    // Dark gaps between the blocks, a little uneven.
    let to_sides = min(pattern, piece.tube - pattern);
    let to_edges = to_sides + select(vec3(0.0), vec3(100.0), abs(normal) > vec3(0.5));
    let to_edge = min(to_edges.x, min(to_edges.y, to_edges.z));
    let gap = 0.05 + 0.05 * noise(p * 3.0);
    let worn = mix(0.3, 1.0, smoothstep(gap - blur * 0.5, gap + 0.08 + blur * 0.5, to_edge));
    return color * shade * worn;
}

// How much light a surface gets, without the sun. It has the colours of the sky on the side that it faces, and of
// the ocean on undersides.
@if(!PREPASS_PIPELINE)
fn ambient_light(world_normal: vec3<f32>) -> vec3<f32> {
    return textureSampleLevel(sky_texture, sky_sampler, soft_uv(world_normal), 0.0).rgb;
}

// How much of the sun gets to a surface, from 0 to 1.
@if(!PREPASS_PIPELINE)
fn sunlight(world_p: vec3<f32>, world_normal: vec3<f32>, pixel_at: vec2<f32>) -> f32 {
    if dot(world_normal, to_sun()) <= 0.0 {
        return 0.0;
    }
    let at = vec4(world_p, 1.0);
    let depth = (view.view_from_world * at).z;
    return fetch_directional_shadow(0u, at, world_normal, depth, pixel_at);
}

// A material from the file, lit by the sun and the sky. The last part is the opacity.
@if(!PREPASS_PIPELINE && OWN_LOOK)
fn own_look(surface: Surface, m: mat4x4<f32>, world_p: vec3<f32>, ray: vec3<f32>, pattern: vec3<f32>, normal: vec3<f32>, rough: f32, blur: f32, pixel: f32, pixel_at: vec2<f32>) -> vec4<f32> {
    let found = sample_surface(surface, pattern, normal, blur);
    let color = found.color * rough;
    let smooth_normal = (m * vec4(normal, 0.0)).xyz;
    let world_normal = normalize((m * vec4(found.normal, 0.0)).xyz);
    let sun = sun_color(vec3(1.0, 0.95, 0.85)) * 2.4 * sunlight(world_p, smooth_normal, pixel_at);
    let facing = max(-dot(ray, world_normal), 0.02);

    let lamps = lamps_at(world_p, smooth_normal, world_normal, -ray, found.roughness, pixel_at);
    let matte = color * (1.0 - found.metallic) * (ambient_light(world_normal) * 1.6 + sun * max(dot(world_normal, to_sun()), 0.0) + lamps.matte * 2.4 / USUAL);
    let shine = reflected(color, found.metallic, found.roughness, facing);
    // Rough surfaces mirror a blur of everything around them, which isn't worth a look at the sky.
    let mirrored = reflect(ray, world_normal);
    var around = ambient_light(mirrored) * 1.6;
    let sharp = 1.0 - smoothstep(0.05, 0.4, found.roughness);
    if sharp > 0.0 {
        around = mix(around, surroundings(world_p + smooth_normal * 0.05, mirrored, pixel), sharp);
    }
    let gleam = sun * highlight(world_normal, -ray, to_sun(), found.roughness) + lamps.gleam * 2.4 / USUAL;
    let light = matte + shine * (around + gleam) + found.glow;
    // What is mirrored doesn't fade along with the rest.
    let opacity = clamp(mix(found.opacity, 1.0, max(shine.r, max(shine.g, shine.b))), 0.0, 1.0);
    return vec4(to_screen(light), opacity);
}

// Upright planks with dark gaps between them and iron bands across, or splinters where they broke. An alpha
// of 0.15 stands for it.
@if(!PREPASS_PIPELINE)
fn wood(color: vec3<f32>, pattern: vec3<f32>, normal: vec3<f32>, broken: bool, blur: f32) -> vec3<f32> {
    let near = clamp(1.0 - blur * 2.5, 0.0, 1.0);
    // The grain runs up the planks.
    let grain = noise(pattern * vec3(9.0, 0.6, 9.0)) * 0.6 + noise(pattern * vec3(31.0, 1.7, 31.0)) * 0.4 * near;
    if broken {
        // Fresh wood is paler, unless its colour was chosen for it.
        let pale = select(0.5, 0.0, piece.inside.a >= 0.0);
        return mix(color, vec3(0.55, 0.38, 0.20), pale) * (0.55 + 0.8 * grain);
    }
    let at = on_face(pattern, normal);
    if abs(normal.y) < 0.5 {
        let band = line_coverage((at.y - BANDS.x) / BANDS.y, BAND_WIDTH / BANDS.y, blur / BANDS.y);
        let gap = line_coverage(at.x / PLANK, 0.025 / PLANK, blur / PLANK);
        let shade = 0.75 + 0.35 * hash(vec3(floor(at.x / PLANK), 3.0, 7.0));
        let plank = color * shade * (0.6 + 0.8 * grain) * (1.0 - 0.8 * gap);
        return mix(plank, vec3(0.03, 0.031, 0.034) * (0.7 + 0.6 * grain), band);
    }
    return color * (0.6 + 0.8 * grain);
}

// Iron plates with riveted straps over their joints, a little rusty. An alpha of 0.2 stands for it.
@if(!PREPASS_PIPELINE)
fn iron(color: vec3<f32>, pattern: vec3<f32>, normal: vec3<f32>, broken: bool, blur: f32) -> vec3<f32> {
    let near = clamp(1.0 - blur * 2.5, 0.0, 1.0);
    let grain = mix(0.5, noise(pattern * 23.0), near);
    if broken {
        return color * (0.9 + 0.4 * grain);
    }
    let rust = smoothstep(0.55, 0.85, noise(pattern * vec3(1.9, 0.7, 1.9)) * 0.7 + noise(pattern * 7.0) * 0.3);
    let metal = mix(color, vec3(0.16, 0.062, 0.028), 0.55 * rust) * (0.8 + 0.4 * grain);
    if abs(normal.y) >= 0.5 {
        return metal;
    }
    let at = on_face(pattern, normal);
    // How far it is from the middle of the nearest upright strap, and of the nearest level one.
    let off = abs(at - PLATES * round(at / PLATES));
    let strap = max(
        line_coverage(at.x / PLATES.x, STRAP_WIDTH / PLATES.x, blur / PLATES.x),
        line_coverage(at.y / PLATES.y, STRAP_WIDTH / PLATES.y, blur / PLATES.y));
    let edge = abs(min(off.x, off.y) - 0.5 * STRAP_WIDTH);
    let groove = 1.0 - smoothstep(0.012, 0.03 + blur, edge);
    // Rivets go along each strap. They are light on top and dark around, as if they stuck out.
    let along = select(at.x, at.y, off.x < off.y);
    let place = vec2(min(off.x, off.y), along - RIVETS * (floor(along / RIVETS) + 0.5));
    let from_rivet = length(place);
    let rivet = 1.0 - smoothstep(RIVET - blur, RIVET + blur + 0.005, from_rivet);
    let ring = 1.0 - smoothstep(RIVET + 0.01, RIVET + 0.035 + blur, from_rivet);
    let shade = mix(1.0, 1.35, strap) * (1.0 - 0.6 * groove * near) * (1.0 - 0.55 * ring * near);
    return metal * mix(shade, 2.2, rivet * near);
}

// Packed snow: nearly white all over, with lumps, a fine grain and a crystal that glitters here and there. An alpha of
// 0.4 stands for it, and 0.45 for sand.
@if(!PREPASS_PIPELINE)
fn packed_snow(color: vec3<f32>, pattern: vec3<f32>, ray: vec3<f32>, normal: vec3<f32>, blur: f32, direct: f32) -> vec3<f32> {
    let near = clamp(1.0 - blur * 40.0, 0.0, 1.0);
    let lumps = noise(pattern * 2.3) * 0.5 + noise(pattern * 9.0) * 0.5;
    let grain = noise(pattern * 90.0) - 0.5;
    let crystal = hash(floor(pattern / 0.006) + floor(ray * 24.0) * 7.0);
    let glitter = step(0.995, crystal) * near * step(0.05, direct);
    return color * (0.84 + 0.2 * lumps + 0.16 * grain * near + 1.2 * glitter);
}

// Damp sand, with grains of many shades in thin layers.
@if(!PREPASS_PIPELINE)
fn sand(color: vec3<f32>, pattern: vec3<f32>, blur: f32) -> vec3<f32> {
    let near = clamp(1.0 - blur * 60.0, 0.0, 1.0);
    let layers = noise(pattern * vec3(0.8, 14.0, 0.8)) - 0.5;
    let patches = noise(pattern * 1.7) - 0.5;
    let grain = hash(floor(pattern / 0.004)) - 0.5;
    return color * (1.0 + 0.16 * layers + 0.24 * patches + 0.5 * grain * near);
}

// Coarse spots from nearly black to pale, lit by the sun, the sky and `lamps`. An alpha of 0.3 stands for it. `p` is
// relative to the centre of the box, and `m` is where the piece is.
@if(!PREPASS_PIPELINE)
fn coarse_noise(color: vec3<f32>, lamps: vec3<f32>, m: mat4x4<f32>, p: vec3<f32>, pattern: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let sun = to_local_dir(m, to_sun());
    // Narrow spaces are darker, and the rest of the piece can block the sun.
    var open = 1.0;
    var direct = max(dot(normal, sun), 0.0);
    @if(!LOOSE) {
        open = clamp(0.35 + 0.25 * distance_at(p + normal * 2.0), 0.35, 1.0);
        if direct > 0.0 && trace(p + normal * piece.cell * 0.5, sun, 0.0).found {
            direct = 0.0;
        }
    }
    let grain = 0.6 * noise(pattern) + 0.4 * noise(pattern * 3.0 + 17.0);
    let spots = color * mix(0.2, 1.8, smoothstep(0.2, 0.8, grain));
    let ambient = ambient_light((m * vec4(normal, 0.0)).xyz) * open;
    return spots * ((direct * sun_color(vec3(1.0)) + lamps / USUAL) * 0.9 + ambient);
}

// What ragdolls are made of inside: blood red, with white fat and gristle in blotches and thin streaks. An alpha of
// 0.35 stands for it.
@if(!PREPASS_PIPELINE)
fn flesh(pattern: vec3<f32>, blur: f32) -> vec3<f32> {
    let near = clamp(1.3 - blur * 60.0, 0.0, 1.0);
    let bend = vec3(noise(pattern * 23.0), noise(pattern * 23.0 + 9.1), noise(pattern * 23.0 + 21.7)) - 0.5;
    let p = pattern + bend * 0.035;
    let blotches = 0.65 * noise(p * 38.0) + 0.35 * noise(p * 95.0 + 5.0);
    // Where noise passes its middle there are lines, and this makes those white as well.
    let streaks = 1.0 - smoothstep(0.0, 0.09, abs(noise(p * vec3(60.0, 26.0, 60.0) + 40.0) - 0.5));
    let grain = mix(0.5, noise(pattern * 240.0), near);
    let white = clamp(smoothstep(0.55, 0.66, blotches) + 0.55 * streaks * near, 0.0, 1.0);
    let red = mix(vec3(0.16, 0.003, 0.004), vec3(0.50, 0.012, 0.012), noise(p * 55.0 + 13.0));
    return mix(red, vec3(0.80, 0.60, 0.52), white) * (0.75 + 0.5 * grain);
}

// The edge of glass where it was cut or broken: dark, with the sheen of dull metal. `ray` and `normal` are in world
// space. Such edges are narrow, so nothing shows through them, and of all there is to mirror they only have
// the sky. That is a lot less work than the panes.
@if(!PREPASS_PIPELINE)
fn glass_edge(color: vec3<f32>, ray: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    // Thick glass is dark and a little green when seen from the side, whatever its colour.
    let tint = mix(color, vec3(0.6), 0.5) * vec3(0.34, 0.50, 0.47);
    let mirrored = reflect(ray, normal);
    let lift = smoothstep(-0.3, 0.7, mirrored.y);
    // Seldom straight down, where there is no photograph.
    let above = sky(normalize(vec3(mirrored.x, max(mirrored.y, 0.1), mirrored.z)));
    let around = mix(ground() * 0.7, above, lift);
    let glancing = pow(1.0 - max(-dot(ray, normal), 0.0), 3.0);
    let glint = pow(max(dot(mirrored, to_sun()), 0.0), 16.0);
    return tint * (0.25 * ambient_light(normal) + around * mix(0.45, 1.6, glancing)) + sun_color(vec3(1.0, 0.95, 0.85)) * 0.6 * glint;
}

// The point of the mesh that is being drawn, `t` away from the eye.
@if(!PREPASS_PIPELINE && MODEL && !LOOSE)
fn on_model(in: VertexOutput, m: mat4x4<f32>, t: f32) -> Hit {
    var hit: Hit;
    hit.found = true;
    hit.t = t;
    hit.carved = false;
    // Lit as the grid would be, or everything would look a little different after the first cut. The grid doesn't
    // know the sides of the box, though.
    let p = to_local_dir(m, in.world_position.xyz - m[3].xyz) / scale_of(mesh_functions::get_world_from_local(in.instance_index));
    let modelled = normalize(to_local_dir(m, in.world_normal));
    let side = step(vec3(0.9999), abs(modelled)) * step(piece.half_size - abs(p), vec3(0.01 * piece.cell));
    if max(side.x, max(side.y, side.z)) > 0.0 {
        hit.face_normal = side * sign(modelled);
    } else {
        hit.face_normal = outside_normal(p);
    }
    return hit;
}

// A chunk that broke off, as the matrix that turns it.
@if(!PREPASS_PIPELINE && LOOSE)
fn chunk_turn(rotation: vec4<f32>) -> mat4x4<f32> {
    let q = normalize(rotation);
    return mat4x4(
        vec4(rotate(q, vec3(1.0, 0.0, 0.0)), 0.0),
        vec4(rotate(q, vec3(0.0, 1.0, 0.0)), 0.0),
        vec4(rotate(q, vec3(0.0, 0.0, 1.0)), 0.0),
        vec4(0.0, 0.0, 0.0, 1.0),
    );
}

// The stage of the fire at a point, as in the engine's `fire.rs`, and how black it is there, from 0 to 1.
@if(BURNT && !BURNT_WHOLE && !PREPASS_PIPELINE)
fn burnt_at(p: vec3<f32>) -> vec2<f32> {
    let node = (p + piece.half_size) / piece.cell;
    return textureSampleLevel(burn, grid_sampler, (node + 0.5) / piece.dims, 0.0).rg * vec2(9.0, 1.0);
}

// The same for a leaf with this tag. Some parts of it are ahead of others.
@if(BURNT_WHOLE && !PREPASS_PIPELINE)
fn leaf_burnt_at(pattern: vec3<f32>, tag: u32) -> vec2<f32> {
    let stage = f32(tag & 0xffu) / 8.0;
    if stage == 0.0 {
        // It was put out.
        return vec2(0.0, 1.0);
    }
    let own = stage + (noise(pattern * 2.6) - 0.5) * 1.4;
    return vec2(own, smoothstep(0.9, 1.9, own));
}

// What a colour turns into where there is or was a fire: black, with glowing cracks, under flames, or ash. `light` is
// what falls on it, and `burnt` is from above.
@if(BURNT && !PREPASS_PIPELINE)
fn scorched(color: vec3<f32>, light: vec3<f32>, pattern: vec3<f32>, world_p: vec3<f32>, burnt: vec2<f32>) -> vec3<f32> {
    let stage = burnt.x;
    let t = globals.time;
    let coarse = noise(pattern * 7.0);
    let fine = noise(pattern * 31.0 + 9.0);
    // Black creeps ahead in uneven patches.
    let black = smoothstep(0.25, 0.75, burnt.y + (coarse - 0.5) * 0.45);
    let coal = to_screen(vec3(0.020, 0.018, 0.017) * (0.5 + 1.2 * fine) * light * mix(1.0, 1.6, clamp(stage, 0.0, 1.0)));
    var result = mix(color, coal, black * 0.95);

    // Embers: cracks that glow, and slowly come and go.
    let heat = smoothstep(1.4, 2.7, stage) * (1.0 - smoothstep(6.4, 7.2, stage));
    if heat > 0.0 {
        let cracks = 1.0 - smoothstep(0.02, 0.17, abs(noise(pattern * 17.0 + 3.0) - 0.5));
        let breath = 0.45 + 0.75 * noise(pattern * 4.0 + vec3(0.0, -t * 0.7, t * 0.35));
        let glow = heat * black * breath * (cracks + 0.28 * fine);
        result += vec3(1.0, 0.27, 0.03) * glow;
    }

    // Flames lick up over the surface, highest in the middle of it all.
    let burns = smoothstep(2.75, 3.3, stage) * (1.0 - smoothstep(5.6, 6.2, stage));
    if burns > 0.0 {
        let big = smoothstep(3.7, 4.3, stage) * (1.0 - smoothstep(4.7, 5.3, stage));
        let rise = world_p * vec3(5.5, 2.4, 5.5) - vec3(0.0, t * 3.4, 0.0);
        let bend = noise(rise * 0.7 + vec3(0.0, 0.0, t * 0.8)) - 0.5;
        let lick = 0.62 * noise(rise + bend * 1.8) + 0.38 * noise(rise * 2.3 - vec3(0.0, t * 2.6, 0.0));
        let edge = mix(0.54, 0.38, big);
        let flame = smoothstep(edge, edge + 0.17, lick) * burns;
        let hot = smoothstep(edge + 0.12, edge + 0.36, lick);
        let fire = mix(vec3(0.98, 0.25, 0.02), vec3(1.0, 0.80, 0.28), hot);
        result = mix(result, fire, flame * 0.88);
    }

    // Ash.
    let grey = smoothstep(6.6, 7.4, stage + (coarse - 0.5) * 0.6);
    let ash = to_screen(vec3(0.30, 0.29, 0.28) * (0.55 + 0.7 * fine) * light * 1.6);
    return mix(result, ash, grey);
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput) -> ColorOutput {
    @if(LOOSE)
    let scale = 1.0;
    @if(LOOSE)
    let m = chunk_turn(in.color);
    @if(!LOOSE)
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    @if(!LOOSE)
    let scale = scale_of(world_from_local);
    @if(!LOOSE)
    let m = unscaled(world_from_local);
    let eye = view.world_position;
    let ray = normalize(in.world_position.xyz - eye);
    let origin = to_local_dir(m, eye - m[3].xyz) / scale;
    let dir = to_local_dir(m, ray);
    @if(LOOSE)
    let hit = Hit(true, distance(in.world_position.xyz, eye), false, normalize(to_local_dir(m, in.world_normal)));
    @if(MODEL && !LOOSE)
    let hit = on_model(in, m, distance(in.world_position.xyz, eye) / scale);
    @if(!MODEL)
    let hit = trace(origin, dir, 0.0);
    @if(!MODEL) {
        if !hit.found {
            discard;
        }
    }

    let p = origin + dir * hit.t;
    let world_p = eye + ray * hit.t * scale;
    // Patterns are fixed to the original tower, so broken pieces keep theirs.
    @if(LOOSE)
    let pattern = vec3(in.uv, in.uv_b.x);
    @if(!LOOSE)
    let pattern = p + piece.half_size + piece.tower_corner;
    // Size of one pixel at a distance of 1 m.
    let pixel = 2.0 / (view.clip_from_view[1][1] * view.viewport.w);
    var color: vec3<f32>;
    // Only panes of glass let anything through.
    var opacity = 1.0;
    // Whether this is a surface that wasn't there at first.
    var fresh = hit.carved && !on_skin(pattern);
    if fresh && piece.color.a >= 0.5 && barely_scraped(p) {
        fresh = false;
    }
    @if(LOOSE) {
        fresh = true;
    }
    var look = piece.color;
    if fresh && piece.inside.a >= 0.0 {
        look = piece.inside;
    }
    var own = false;
    @if(OWN_LOOK) {
        // The inside is up to the outside, unless it has a material.
        var surface_of = piece.outside;
        if fresh && piece.inside.a >= 0.0 {
            surface_of = piece.within;
        }
        own = surface_of.layers.w > 0.0;
        if own {
            let normal = select(hit.face_normal, carved_normal(p), hit.carved);
            let blur = hit.t * pixel / sqrt(max(-dot(dir, normal), 0.05));
            // Without an image, it is at least uneven where it broke.
            let uneven = fresh && surface_of.layers.x < 0.0 && surface_of.color.a == 1.0;
            let rough = select(1.0, 0.7 + 0.5 * noise(pattern / piece.cell * 0.9), uneven);
            let made = own_look(surface_of, m, world_p, ray, pattern, normal, rough, blur, pixel, in.position.xy);
            color = made.rgb;
            opacity = made.a;
        }
    }
    if own {
        // Drawn already.
    } else if look.a > 0.275 && look.a < 0.325 {
        let normal = select(hit.face_normal, carved_normal(p), hit.carved);
        let world_normal = (m * vec4(normal, 0.0)).xyz;
        let lamps = lamps_at(world_p, world_normal, world_normal, -ray, 1.0, in.position.xy);
        color = coarse_noise(look.rgb, lamps.matte, m, p, pattern, normal);
    } else if look.a >= 0.5 && fresh {
        let normal = select(hit.face_normal, carved_normal(p), hit.carved);
        color = to_screen(glass_edge(look.rgb, ray, (m * vec4(normal, 0.0)).xyz));
    } else if look.a < 0.5 {
        let normal = select(hit.face_normal, carved_normal(p), hit.carved);
        let world_normal = (m * vec4(normal, 0.0)).xyz;
        let blur = hit.t * pixel / max(-dot(dir, normal), 0.05);
        let direct = max(dot(world_normal, to_sun()), 0.0) * sunlight(world_p, world_normal, in.position.xy);
        let lamps = lamps_at(world_p, world_normal, world_normal, -ray, 0.3, in.position.xy);
        let light = ambient_light(world_normal) + (sun_color(vec3(1.0, 0.95, 0.85)) * direct + lamps.matte / USUAL) * 1.5;
        var surface = look.rgb;
        if look.a > 0.02 && look.a < 0.1 {
            surface = stone(look.rgb, pattern, normal, fresh, blur);
            // Cracks show as dark lines, also where they haven't opened yet.
            let to_crack = -distance_at(p);
            if !fresh && !hit.carved && (piece.tube.x > 0.0 || in_skin(pattern) > to_crack + 0.02) {
                surface *= mix(0.2, 1.0, smoothstep(0.015, 0.06 + blur * 0.5, to_crack));
            }
        } else if look.a > 0.1 && look.a < 0.175 {
            surface = wood(look.rgb, pattern, normal, fresh, blur);
        } else if look.a > 0.1 && look.a < 0.225 {
            surface = iron(look.rgb, pattern, normal, fresh, blur);
        } else if look.a > 0.425 {
            surface = sand(look.rgb, pattern, blur);
        } else if look.a > 0.375 {
            surface = packed_snow(look.rgb, pattern, ray, normal, blur, direct);
        } else if look.a > 0.325 {
            surface = flesh(pattern, blur);
        } else if look.a < 0.1 {
            surface = concrete(look.rgb, pattern, normal, fresh, blur);
        } else if fresh && piece.skin_dims.x + piece.inside.a > 0.0 {
            // A plain colour, but rough where it broke.
            surface *= 0.7 + 0.5 * noise(pattern / piece.cell * 0.9);
        }
        var lit = surface * light * 1.6;
        if look.a > 0.325 && look.a < 0.375 {
            // It is wet.
            let gleam = pow(max(dot(reflect(ray, world_normal), to_sun()), 0.0), 40.0);
            let glancing = 0.04 + 0.4 * pow(1.0 - max(-dot(ray, world_normal), 0.0), 5.0);
            lit += gleam * 0.8 * step(0.01, direct) * sun_color(vec3(1.0)) + lamps.gleam * 0.04 + glancing * ambient_light(world_normal);
        }
        color = to_screen(lit);
    } else {
        let normal = select(hit.face_normal, carved_normal(p), hit.carved);
        let facing = max(-dot(dir, normal), 0.02);
        let at = on_face(pattern, normal);
        let slant = on_face(dir, normal) / facing;
        let blur = hit.t * pixel * sqrt(1.0 + slant * slant);
        // No two panels hang perfectly straight, which breaks up the reflections a little.
        let panel = vec3(floor(at / PANEL + 0.5 * FRAME_WIDTH / PANEL), dot(normal, vec3(1.0, 2.0, 3.0)));
        let tilt = vec3(hash(panel), hash(panel + 7.7), hash(panel + 13.3)) - 0.5;
        let steady = clamp(1.0 - blur.x, 0.0, 1.0);
        // Glass that isn't a box is one piece, without panels.
        let panels = piece.skin_dims.x == 0.0 || piece.tube.x > 0.0;
        let bent = select(vec3(0.0), tilt * 0.012 * steady, panels);
        let mirrored = reflect(dir, normalize(normal + bent));
        let world_dir = (m * vec4(mirrored, 0.0)).xyz;
        // Glass is tinted seen straight on, and a clean mirror at a glancing angle.
        let glancing = pow(1.0 - facing, 5.0);
        let tint = mix(glass_tint(piece.color.rgb), vec3(1.0), glancing);
        // From a little in front of the glass, or rounding would let it see the next sheet of the same wall.
        let in_front = world_p + (m * vec4(normal, 0.0)).xyz * 0.05;
        let glass = surroundings(in_front, world_dir, pixel) * tint;
        let frame = select(0.0, frame_coverage(at, blur), panels);
        color = mix(to_screen(glass), FRAME_COLOR, frame);
        // What is behind it shows through, but less the thicker the glass is and the flatter it is seen.
        let mirror = select(MIRROR, MIRROR_OUTSIDE, dot(normal, piece.outward) > 0.5);
        let clear = (1.0 - mix(mirror, 1.0, glancing)) * exp(-MURK * depth_below(p, normal));
        // Glass that is filled with something else is only a pane in front of that.
        let filled = piece.inside.a >= 0.0 && piece.inside.a < 0.5;
        opacity = select(mix(1.0 - clear, 1.0, frame), 1.0, filled);
    }

    @if(BURNT && !LOOSE) {
        @if(BURNT_WHOLE)
        let tag = mesh_functions::get_tag(in.instance_index);
        // No two leaves look the same, though they share their shapes.
        @if(BURNT_WHOLE)
        let own_pattern = pattern + f32(tag >> 8u) * 1.37;
        @if(BURNT_WHOLE)
        let burnt = leaf_burnt_at(own_pattern, tag);
        @if(!BURNT_WHOLE)
        let own_pattern = pattern;
        @if(!BURNT_WHOLE)
        let burnt = burnt_at(p);
        @if(BURNT_WHOLE) {
            // At last it falls to pieces.
            if noise(own_pattern * 11.0) < (burnt.x - 7.4) / 1.3 {
                discard;
            }
        }
        if burnt.y > 0.01 {
            let normal = (m * vec4(select(hit.face_normal, carved_normal(p), hit.carved), 0.0)).xyz;
            let direct = max(dot(normal, to_sun()), 0.0) * sunlight(world_p, normal, in.position.xy);
            let lamps = lamps_at(world_p, normal, normal, -ray, 1.0, in.position.xy);
            let light = ambient_light(normal) + (sun_color(vec3(1.0, 0.95, 0.85)) * direct + lamps.matte / USUAL) * 1.5;
            color = scorched(color, light, own_pattern, world_p, burnt);
            // Nobody can see through soot.
            opacity = mix(opacity, 1.0, 0.95 * smoothstep(0.25, 0.75, burnt.y));
        }
    }

    var out: ColorOutput;
    color = under_water(min(color, vec3(1.0)), distance(world_p, eye));
    out.color = vec4(color * opacity, opacity);
    @if(!PLAIN && !MODEL) {
        let clip = view.clip_from_world * vec4(world_p, 1.0);
        out.depth = clip.z / clip.w;
    }
    return out;
}
