// The sky behind everything. It is drawn last of all that is solid, so only where nothing hides it.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import sdfengine_bevy::haze::under_water;
import sdfengine::heavens::heavens;
import sdfengine::now::Heavens;
import sdfengine_bevy::sky::to_screen;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> now: Heavens;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var clouds: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var clouds_sampler: sampler;

struct Corner {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
}

struct Seen {
    @builtin(position) position: vec4<f32>,
    @location(0) towards: vec3<f32>,
}

@vertex
fn vertex(in: Corner) -> Seen {
    let place = mesh_functions::get_world_from_local(in.instance_index);
    let p = (place * vec4(in.position, 1.0)).xyz;
    var out: Seen;
    out.position = view.clip_from_world * vec4(p, 1.0);
    // Infinitely far away, so everything else is in front.
    out.position.z = 0.0;
    out.towards = p - view.world_position;
    return out;
}

@fragment
fn fragment(in: Seen) -> @location(0) vec4<f32> {
    let dir = normalize(in.towards);
    let px = max(length(dpdx(dir)), length(dpdy(dir)));
    let light = heavens(now, clouds, clouds_sampler, view.world_position, dir, px);
    // Less than one step of what a screen can show, so that slow gradients have no edges.
    let grain = fract(52.9829189 * fract(dot(in.position.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
    let color = under_water(to_screen(light), 1000.0) * (1.0 + grain * 0.02);
    return vec4(color, 1.0);
}
