import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals, lights};
import sdfengine_bevy::light::{sun_color, to_sun};

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2(0.0, 1.0);
    return mix(
        mix(hash(i), hash(i + e.yx), u.x),
        mix(hash(i + e.xy), hash(i + e.yy), u.x),
        u.y,
    );
}

// A flame: a tongue that is wide below and pointed above, torn by noise that rises through it. `age` goes from 0 to 1.
fn flame(uv: vec2<f32>, seed: f32, age: f32, alpha: f32) -> vec4<f32> {
    let at = (uv - 0.5) / 0.4;
    // 0 at the bottom and 1 at the top.
    let up = 0.5 + 0.5 * at.y;
    let rise = vec2(at.x * 1.5 + seed * 13.0, at.y * 1.1 - globals.time * 2.6 + seed * 7.0);
    let torn = 0.6 * noise(rise * 1.6) + 0.4 * noise(rise * 3.7);
    let sway = (noise(vec2(seed * 5.0 + globals.time * 1.7, at.y * 1.2)) - 0.5) * up * 0.9;
    let width = 0.72 * pow(1.0 - up, 0.55) * smoothstep(0.0, 0.18, up);
    let inside = 1.0 - abs(at.x - sway) / max(width, 0.01);
    let body = inside * 0.9 + (torn - 0.55) * 1.5 - age * 1.1;
    let dense = smoothstep(0.0, 0.45, body) * smoothstep(0.0, 0.12, up) * step(0.01, width);
    let heat = clamp(body * 1.1 - up * 0.35, 0.0, 1.0);
    let color = mix(vec3(0.95, 0.17, 0.01), vec3(1.0, 0.72, 0.18), smoothstep(0.1, 0.8, heat));
    return vec4(color * 1.25, dense * alpha * 0.8);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if in.uv.x < 0.0 {
        // A spark, which shines by itself, brighter than anything lit.
        return vec4(in.color.rgb * 2.2, in.color.a);
    }

    if in.uv.x >= 100.0 {
        let seed = floor(in.uv.x) - 100.0;
        return flame(vec2(fract(in.uv.x), in.uv.y), seed, in.color.r, in.color.a);
    }

    // A puff of dust: a soft ball with a cloudy pattern, lit from the sun's side.
    let seed = floor(in.uv.x);
    let at = (vec2(in.uv.x - seed, in.uv.y) - 0.5) / 0.4;
    let radius = length(at);
    let q = at * 1.7 + seed * 17.0;
    let cloud = 0.65 * noise(q) + 0.35 * noise(q * 2.7);
    let alpha = in.color.a * smoothstep(1.0, 0.1, radius + (0.5 - cloud) * 0.9);
    if alpha < 0.004 {
        discard;
    }
    let right = normalize(view.world_from_view[0].xyz);
    let up = normalize(view.world_from_view[1].xyz);
    let back = normalize(view.world_from_view[2].xyz);
    let normal = right * at.x + up * at.y + back * sqrt(max(1.0 - radius * radius, 0.0));
    let around = 0.12 + 1.5 * lights.ambient_color.rgb;
    let lit = around + (0.30 + 0.45 * dot(normal, to_sun())) * sun_color(vec3(1.0));
    return vec4(in.color.rgb * lit, alpha);
}
