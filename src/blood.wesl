// Draws the surface of blood: dark red, wet, with the sky mirrored in it.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::shadows::fetch_directional_shadow;
import sdfengine_bevy::light::{USUAL, lamps_at, sun_color, to_sun};
import sdfengine_bevy::sky::{sky_uv, soft_uv, to_screen};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var sky_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_sampler: sampler;

const COLOR: vec3<f32> = vec3<f32>(0.115, 0.0015, 0.002);

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position;
    let normal = normalize(in.world_normal);
    let look = normalize(p.xyz - view.world_position);
    let facing = max(-dot(look, normal), 0.0);
    var shaded = 0.0;
    if dot(normal, to_sun()) > 0.0 {
        let depth = (view.view_from_world * p).z;
        shaded = fetch_directional_shadow(0u, p, normal, depth, in.position.xy);
    }
    let lamps = lamps_at(p.xyz, normal, normal, -look, 0.2, in.position.xy);
    let direct = max(dot(normal, to_sun()), 0.0) * shaded;
    let ambient = textureSampleLevel(sky_texture, sky_sampler, soft_uv(normal), 0.0).rgb;
    let body = COLOR * (ambient + 1.4 * (direct * sun_color(vec3(1.0)) + lamps.matte / USUAL)) * 1.6;

    var dir = reflect(look, normal);
    dir.y = abs(dir.y);
    let sky = textureSampleLevel(sky_texture, sky_sampler, sky_uv(dir), 0.0).rgb;
    let fresnel = 0.035 + 0.965 * pow(1.0 - facing, 5.0);
    let glint = pow(max(dot(dir, to_sun()), 0.0), 300.0) * 4.0 * shaded * sun_color(vec3(1.0)) + lamps.gleam * 0.04;
    return vec4(to_screen(mix(body, min(sky, vec3(3.0)), fresnel * 0.7) + glint), 1.0);
}
