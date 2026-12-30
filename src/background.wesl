import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import sdfengine::haze::under_water;
import sdfengine::sky::{sky_uv, unpack_sky, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;

struct Output {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fragment(in: VertexOutput) -> Output {
    let dir = normalize(in.world_position.xyz - view.world_position);
    let stored = textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb;
    var out: Output;
    out.color = vec4(under_water(to_screen(unpack_sky(stored, dir)), 1000.0), 1.0);
    // Infinitely far away, so everything else is in front.
    out.depth = 0.0;
    return out;
}
