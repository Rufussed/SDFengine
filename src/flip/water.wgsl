// One step of the simulated water on the graphics chip. It does the same as `flip.rs`, `grid.rs` and
// `pressure.rs`, function by function, so changes there belong here too. Lengths are in cells, and
// speeds in cells per second. `web/water-gpu.js` runs the entry points in order.

struct Settings {
    // Cells along each axis, and the number of particles.
    size: vec3i,
    particles: i32,
    // Size of a cell in metres, seconds per step, and downwards speed gained per step.
    cell: f32,
    dt: f32,
    fall: f32,
    max_speed: f32,
    // How much of their own momentum particles keep, distance to walls, and particles in a full cell.
    keep: f32,
    gap: f32,
    per_cell: f32,
    shore: f32,
    // How hard uneven density is pushed out, and how much of it is left alone.
    spread_out: f32,
    even: f32,
    rate: f32,
    max_loose: i32,
}

struct Particle {
    // Water that is gone has a 0 in `there`.
    position: vec3f,
    there: f32,
    velocity: vec3f,
    unused: f32,
}

struct Field {
    density: f32,
    speed: f32,
    // Water that flows out in all if nothing is done, and one over how open the faces are.
    outflow: f32,
    share: f32,
}

@group(0) @binding(0) var<uniform> settings: Settings;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
// Sums over particles. For each cell in turn: speed and weight on the faces across x, y and z, how
// many particles, their weight, and their speed. Then come the totals.
@group(0) @binding(2) var<storage, read_write> sums: array<atomic<i32>>;
// For the faces across each axis: the speed now, and before there was any pressure.
@group(0) @binding(3) var<storage, read_write> faces: array<vec2f>;
@group(0) @binding(4) var<storage, read_write> pressure: array<f32>;
// How open the faces on the low sides are, one byte each, then flags. And `room`, as in `walls.rs`.
@group(0) @binding(5) var<storage, read> walls: array<vec2u>;
@group(0) @binding(6) var<storage, read> distances: array<f32>;
@group(0) @binding(7) var<storage, read> motion: array<vec4f>;
@group(0) @binding(8) var<storage, read_write> field: array<Field>;
// What goes back to the processor. For each cell density and speed in one number, and the pressure.
// Then the loose particles.
@group(0) @binding(9) var<storage, read_write> results: array<u32>;

// Atomics only add whole numbers, so everything is scaled up by this.
const FIXED = 16384.0;
const FILLED = 24u;
const NEAR = 25u;
// Slots in `sums`, times the number of cells.
const WEIGHT = 3;
const COUNT = 6;
const DENSITY = 7;
const SPEED = 8;
// The totals after those: particles, their speed (more coarsely), the highest, and the loose ones.
const TOTALS = 9;

fn cells() -> i32 { return settings.size.x * settings.size.y * settings.size.z; }
fn index(n: vec3i) -> i32 { return n.x + settings.size.x * (n.z + settings.size.z * n.y); }
fn stride(axis: i32) -> i32 {
    return select(select(settings.size.x, settings.size.x * settings.size.z, axis == 1), 1, axis == 0);
}
fn flat(id: vec3u) -> i32 { return i32(id.x + id.y * 65536u); }

fn opening(axis: i32, i: i32) -> f32 { return f32((walls[i].x >> (8u * u32(axis))) & 255u) / 255.0; }
fn fills(i: i32) -> bool { return ((walls[i].x >> FILLED) & 1u) == 1u; }
fn is_near(i: i32) -> bool { return ((walls[i].x >> NEAR) & 1u) == 1u; }

struct Corner { at: i32, weight: f32 }

// One of the 8 points around `p` on a grid of points, and how much it counts.
fn corner_in(p: vec3f, size: vec3i, k: i32) -> Corner {
    let base = floor(p);
    let f = p - base;
    let o = vec3i(k & 1, (k >> 2) & 1, (k >> 1) & 1);
    let w = select(1.0 - f, f, o == vec3i(1));
    let n = vec3i(base) + o;
    return Corner(n.x + size.x * (n.z + size.z * n.y), w.x * w.y * w.z);
}
// The same among the faces across an axis, or among the cells if the axis is -1.
fn corner(p: vec3f, axis: i32, k: i32) -> Corner {
    var q = p - 0.5;
    if (axis >= 0) { q[axis] += 0.5; }
    return corner_in(q, settings.size, k);
}

fn wall_distance(p: vec3f) -> f32 {
    let points = settings.size * 2 + 1;
    let g = clamp(p * 2.0, vec3f(0.0), vec3f(points - 1) - 0.01);
    var sum = 0.0;
    for (var k = 0; k < 8; k++) {
        let c = corner_in(g, points, k);
        sum += distances[c.at] * c.weight;
    }
    return sum;
}

// The way out of the nearest solid.
fn away(p: vec3f) -> vec3f {
    let e = vec2f(0.25, 0.0);
    let slope = vec3f(
        wall_distance(p + e.xyy) - wall_distance(p - e.xyy),
        wall_distance(p + e.yxy) - wall_distance(p - e.yxy),
        wall_distance(p + e.yyx) - wall_distance(p - e.yyx),
    );
    let steep = length(slope);
    return select(vec3f(0.0, 1.0, 0.0), slope / max(steep, 1e-9), steep > 1e-9);
}

fn is_past_shore(p: vec3f) -> bool {
    let rounding = 12.0;
    let half = vec2f(settings.size.xz) * 0.5;
    let out = abs(p.xz - half) - (half - rounding);
    let edge = length(max(out, vec2f(0.0))) + min(max(out.x, out.y), 0.0) - rounding;
    let wave = sin(p.x * 0.31) + sin(p.z * 0.37 + 1.0) + sin(p.x * 0.83 - p.z * 0.71);
    return edge > -1.0 - (settings.shore - 1.0) * (0.5 + wave / 6.0);
}

@compute @workgroup_size(64)
fn clear(@builtin(global_invocation_id) id: vec3u) {
    let i = flat(id);
    // One more round than there are cells, for the totals.
    if (i > cells()) { return; }
    if (i == cells()) {
        for (var k = 0; k < 4; k++) { atomicStore(&sums[TOTALS * cells() + k], 0); }
        return;
    }
    for (var k = 0; k < TOTALS; k++) { atomicStore(&sums[i + k * cells()], 0); }
}

// Moves every particle by its own speed, and keeps it out of the walls.
@compute @workgroup_size(64)
fn fly(@builtin(global_invocation_id) id: vec3u) {
    let me = i32(id.x);
    if (me >= settings.particles || particles[me].there == 0.0) { return; }
    var p = particles[me].position;
    var v = particles[me].velocity;
    v *= min(1.0, settings.max_speed / max(length(v), 1e-6));
    let hi = vec3f(settings.size) - 1.01;
    let hops = max(1.0, ceil(length(v) * settings.dt));
    var gone = false;
    for (var hop = 0.0; hop < hops; hop += 1.0) {
        p += v * settings.dt / hops;
        gone = any(p < vec3f(1.0)) || any(p > hi);
        if (gone) { break; }
        let i = index(vec3i(p));
        if (is_near(i)) {
            let distance = wall_distance(p);
            if (distance < settings.gap) {
                let normal = away(p);
                v -= normal * min(dot(v - motion[i].xyz, normal), 0.0);
                p = clamp(p + normal * (settings.gap - distance), vec3f(1.0), hi);
            }
        }
    }
    if (gone || is_past_shore(p)) {
        particles[me].there = 0.0;
        return;
    }
    v.y -= settings.fall;
    particles[me].position = p;
    particles[me].velocity = v;
}

// Adds up the particles around each cell and each face.
@compute @workgroup_size(64)
fn scatter(@builtin(global_invocation_id) id: vec3u) {
    let me = i32(id.x);
    if (me >= settings.particles || particles[me].there == 0.0) { return; }
    let p = particles[me].position;
    let v = particles[me].velocity;
    let here = index(vec3i(p));
    atomicAdd(&sums[here + COUNT * cells()], 1);

    // Walls don't take any, so what would be theirs goes to the others.
    var open = 1.0;
    let close = is_near(here);
    if (close) {
        open = 0.0;
        for (var k = 0; k < 8; k++) {
            let c = corner(p, -1, k);
            open += select(c.weight, 0.0, fills(c.at));
        }
    }
    let speed = length(v);
    for (var k = 0; k < 8; k++) {
        let c = corner(p, -1, k);
        if (close && fills(c.at)) { continue; }
        let weight = c.weight / max(open, 1e-3);
        atomicAdd(&sums[c.at + DENSITY * cells()], i32(round(weight * FIXED)));
        atomicAdd(&sums[c.at + SPEED * cells()], i32(round(weight * speed * FIXED)));
    }
    for (var axis = 0; axis < 3; axis++) {
        for (var k = 0; k < 8; k++) {
            let c = corner(p, axis, k);
            atomicAdd(&sums[c.at + axis * cells()], i32(round(c.weight * v[axis] * FIXED)));
            atomicAdd(&sums[c.at + (axis + WEIGHT) * cells()], i32(round(c.weight * FIXED)));
        }
    }
}

// How fast the wall in the face between two cells moves along an axis.
fn wall_speed(axis: i32, i: i32, other: i32) -> f32 {
    let a = motion[i][axis];
    let b = motion[other][axis];
    return select(b, a, abs(a) > abs(b));
}

// Turns the sums into averages.
@compute @workgroup_size(64)
fn average(@builtin(global_invocation_id) id: vec3u) {
    let i = flat(id);
    if (i >= cells()) { return; }
    let weight = f32(atomicLoad(&sums[i + DENSITY * cells()]));
    let speed = f32(atomicLoad(&sums[i + SPEED * cells()]));
    let room = max(bitcast<f32>(walls[i].y), 0.2);
    field[i].density = weight / FIXED / (settings.per_cell * room);
    field[i].speed = speed / max(weight, 1.0);
    for (var axis = 0; axis < 3; axis++) {
        let weight = f32(atomicLoad(&sums[i + (axis + WEIGHT) * cells()]));
        let before = f32(atomicLoad(&sums[i + axis * cells()])) / max(weight, 1.0);
        var now = before;
        if (opening(axis, i) == 0.0) { now = wall_speed(axis, i, max(i - stride(axis), 0)); }
        faces[i + axis * cells()] = vec2f(now, before);
    }
}

fn is_wet(i: i32) -> bool { return !fills(i) && atomicLoad(&sums[i + COUNT * cells()]) > 0; }

// What flows across a face, through its opening and along with the wall that fills the rest.
fn across(axis: i32, i: i32) -> f32 {
    return mix(wall_speed(axis, i, i - stride(axis)), faces[i + axis * cells()].x, opening(axis, i));
}

// Finds out how much more flows out of each wet cell than into it.
@compute @workgroup_size(64)
fn measure(@builtin(global_invocation_id) id: vec3u) {
    let i = flat(id);
    if (i >= cells()) { return; }
    field[i].share = 0.0;
    if (!is_wet(i)) {
        pressure[i] = 0.0;
        return;
    }
    var open = 0.0;
    var outflow = 0.0;
    var submerged = true;
    for (var axis = 0; axis < 3; axis++) {
        let step = stride(axis);
        open += opening(axis, i) + opening(axis, i + step);
        outflow += across(axis, i + step) - across(axis, i);
        submerged = submerged && (fills(i - step) || is_wet(i - step));
        submerged = submerged && (fills(i + step) || is_wet(i + step));
    }
    if (open < 0.01) { return; }
    let more = field[i].density - 1.0;
    var excess = 0.0;
    if (more > settings.even) {
        excess = min(more - settings.even, 1.0);
    } else if (more < -settings.even && submerged) {
        excess = more + settings.even;
    }
    field[i].outflow = outflow - settings.spread_out * excess * settings.rate;
    field[i].share = 1.0 / open;
}

// One round of evening out the pressure, for the cells of one colour of a chessboard.
fn even_out(id: vec3u, colour: i32) {
    var n = vec3i(id);
    n.x = n.x * 2 + ((n.y + n.z + colour) & 1);
    if (any(n < vec3i(1)) || any(n >= settings.size - 1)) { return; }
    let i = index(n);
    let share = field[i].share;
    if (share == 0.0) { return; }
    var around = 0.0;
    for (var axis = 0; axis < 3; axis++) {
        let step = stride(axis);
        around += opening(axis, i) * pressure[i - step];
        around += opening(axis, i + step) * pressure[i + step];
    }
    let wanted = (around - field[i].outflow) * share;
    // Water can push but not pull, so that it comes off walls and ceilings.
    pressure[i] = max(0.0, pressure[i] + 1.85 * (wanted - pressure[i]));
}
@compute @workgroup_size(8, 4, 4)
fn red(@builtin(global_invocation_id) id: vec3u) { even_out(id, 0); }
@compute @workgroup_size(8, 4, 4)
fn black(@builtin(global_invocation_id) id: vec3u) { even_out(id, 1); }

// Lets the pressure change the speeds.
@compute @workgroup_size(64)
fn press(@builtin(global_invocation_id) id: vec3u) {
    let i = flat(id);
    if (i >= cells()) { return; }
    for (var axis = 0; axis < 3; axis++) {
        let other = i - stride(axis);
        if (other >= 0 && opening(axis, i) > 0.0) {
            faces[i + axis * cells()].x += pressure[other] - pressure[i];
        }
    }
}

// Lets the particles take over what changed on the grid.
@compute @workgroup_size(64)
fn gather(@builtin(global_invocation_id) id: vec3u) {
    let me = i32(id.x);
    if (me >= settings.particles || particles[me].there == 0.0) { return; }
    let p = particles[me].position;
    var v = particles[me].velocity;
    for (var axis = 0; axis < 3; axis++) {
        var sum = vec3f(0.0);
        for (var k = 0; k < 8; k++) {
            let c = corner(p, axis, k);
            // A face without any particles around knows nothing.
            if (atomicLoad(&sums[c.at + (axis + WEIGHT) * cells()]) > 0) {
                sum += c.weight * vec3f(faces[c.at + axis * cells()], 1.0);
            }
        }
        if (sum.z > 1e-4) {
            let now = sum.x / sum.z;
            let change = now - sum.y / sum.z;
            v[axis] = settings.keep * (v[axis] + change) + (1.0 - settings.keep) * now;
        }
    }
    particles[me].velocity = v;
    let speed = length(v) * settings.cell;
    let totals = TOTALS * cells();
    atomicAdd(&sums[totals], 1);
    atomicAdd(&sums[totals + 1], i32(round(speed * 1024.0)));
    atomicMax(&sums[totals + 2], i32(round(speed * 1024.0)));
}

// Gets the cells ready for the processor.
@compute @workgroup_size(64)
fn report(@builtin(global_invocation_id) id: vec3u) {
    let i = flat(id);
    if (i >= cells()) { return; }
    results[i * 2] = pack2x16float(vec2f(field[i].density, field[i].speed));
    results[i * 2 + 1] = bitcast<u32>(pressure[i]);
}

// Picks out the particles that the surface leaves out. See `is_loose` in `flip.rs`.
@compute @workgroup_size(64)
fn pick_loose(@builtin(global_invocation_id) id: vec3u) {
    let me = i32(id.x);
    if (me >= settings.particles || particles[me].there == 0.0) { return; }
    let p = particles[me].position;
    if (fills(index(vec3i(p)) - stride(1))) { return; }
    for (var k = 0; k < 8; k++) {
        if (field[corner(p, -1, k).at].density >= 0.5) { return; }
    }
    let slot = atomicAdd(&sums[TOTALS * cells() + 3], 1);
    if (slot >= settings.max_loose) { return; }
    let at = cells() * 2 + slot * 6;
    let v = particles[me].velocity;
    for (var axis = 0; axis < 3; axis++) {
        results[at + axis] = bitcast<u32>(p[axis]);
        results[at + 3 + axis] = bitcast<u32>(v[axis]);
    }
}
