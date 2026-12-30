import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import sdfengine::sky::{sky_uv, unpack_sky, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> sun: vec4<f32>;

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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    if in.uv.x < -1.5 {
        // A spark, which shines by itself, brighter than anything lit.
        return vec4(in.color.rgb * 2.2, in.color.a);
    }
    if in.uv.x < 0.0 {
        // A glass shard: a little mirror that flashes as it tumbles.
        let look = normalize(in.world_position.xyz - view.world_position);
        let normal = normalize(in.world_normal);
        let dir = reflect(look, normal);
        let stored = textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb;
        let ground = vec3(0.17, 0.21, 0.13);
        let light = select(ground, unpack_sky(stored, dir), dir.y > 0.0);
        let flash = pow(max(dot(dir, sun.xyz), 0.0), 60.0) * 6.0;
        return vec4(to_screen(light * in.color.rgb + flash), 0.9);
    }

    // A puff of dust: a soft ball with a cloudy pattern, lit from the sun's side.
    let seed = floor(in.uv.x);
    let at = (vec2(in.uv.x - seed, in.uv.y) - 0.5) / 0.4;
    let radius = length(at);
    let q = at * 1.7 + seed * 17.0;
    let cloud = 0.65 * noise(q) + 0.35 * noise(q * 2.7);
    let alpha = in.color.a * smoothstep(1.0, 0.1, radius + (0.5 - cloud) * 0.9);
    let right = normalize(view.world_from_view[0].xyz);
    let up = normalize(view.world_from_view[1].xyz);
    let back = normalize(view.world_from_view[2].xyz);
    let normal = right * at.x + up * at.y + back * sqrt(max(1.0 - radius * radius, 0.0));
    let lit = 0.75 + 0.45 * dot(normal, sun.xyz);
    return vec4(in.color.rgb * lit, alpha);
}
