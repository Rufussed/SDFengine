// Draws matte things of one colour, which is mostly the ground. It comes to the same picture as Bevy's own
// shader for those, by the same sums, but leaves out all that the game has no use for: images, decals
// and so on. The ground fills more of the screen than anything else, so that is worth a lot.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, lights, fog};
import bevy_pbr::render::pbr_lighting::{F_AB, LAYER_BASE, LightingInput, directional_light, perceptualRoughnessToRoughness};
import bevy_pbr::render::pbr_ambient::ambient_light;
import bevy_pbr::render::pbr_functions::{calculate_F0_dielectric, apply_fog};
import bevy_pbr::render::shadows::fetch_directional_shadow;
import sdfengine_bevy::light::lamps_at;

struct Matte {
    // Linear, with the roughness as the last part.
    color: vec4<f32>,
    // Two corners of a box around everything that throws a shadow on this.
    casters_low: vec3<f32>,
    casters_high: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> matte: Matte;

// Whether anything could be between a point and the sun. Most of the ground is out in the open, where this
// saves reading the shadow map many times for each pixel.
fn may_be_shaded(p: vec3<f32>, sun: vec3<f32>) -> bool {
    let safe_sun = select(sun, vec3(1e-6), abs(sun) < vec3(1e-6));
    let t0 = (matte.casters_low - p) / safe_sun;
    let t1 = (matte.casters_high - p) / safe_sun;
    let near = min(t0, t1);
    let far = max(t0, t1);
    let enter = max(near.x, max(near.y, near.z));
    let exit = min(far.x, min(far.y, far.z));
    return exit >= max(enter, 0.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position;
    let normal = normalize(in.world_normal);
    let to_eye = normalize(view.world_position - p.xyz);
    let facing = max(dot(normal, to_eye), 0.0001);
    let color = matte.color.rgb;
    let roughness = matte.color.a;
    // What Bevy gives everything that isn't a metal.
    let shine = calculate_F0_dielectric(vec3(0.5));

    var input: LightingInput;
    input.layers[LAYER_BASE].NdotV = facing;
    input.layers[LAYER_BASE].N = normal;
    input.layers[LAYER_BASE].R = reflect(-to_eye, normal);
    input.layers[LAYER_BASE].perceptual_roughness = roughness;
    input.layers[LAYER_BASE].roughness = perceptualRoughnessToRoughness(roughness);
    input.P = p.xyz;
    input.V = to_eye;
    input.diffuse_color = color;
    input.metallic = 0.0;
    input.F0_dielectric = shine;
    input.F0_metallic = color;
    input.F_ab = F_AB(roughness, facing);

    let sun = lights.directional_lights[0].direction_to_light.xyz;
    var light = vec3(0.0);
    if dot(normal, sun) > 0.0 {
        light = directional_light(0u, &input, true);
        if may_be_shaded(p.xyz, sun) {
            let depth = (view.view_from_world * p).z;
            light *= fetch_directional_shadow(0u, p, normal, depth, in.position.xy);
        }
    }
    let lamps = lamps_at(p.xyz, normal, normal, to_eye, roughness, in.position.xy);
    light += (lamps.matte * color + lamps.gleam * shine) / 3.14159;
    light += ambient_light(p, normal, to_eye, facing, color, shine, roughness, vec3(1.0));
    return apply_fog(fog, vec4(view.exposure * light, 1.0), p.xyz, view.world_position, in.position.xy);
}
