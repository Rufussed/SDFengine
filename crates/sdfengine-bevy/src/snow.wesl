// Draws snow: white and matte, with a fine grain, a little blue where the light has to go through it, and a
// glitter here and there. Sand is drawn here as well: it lets no light through, and its grains differ in colour and lie in
// ripples. The light is worked out by the same sums as in `ground.wesl`.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, lights, fog};
import bevy_pbr::render::pbr_lighting::{F_AB, LAYER_BASE, LightingInput, directional_light, perceptualRoughnessToRoughness};
import bevy_pbr::render::pbr_ambient::ambient_light;
import bevy_pbr::render::pbr_functions::{calculate_F0_dielectric, apply_fog};
import bevy_pbr::render::shadows::fetch_directional_shadow;
import sdfengine_bevy::light::lamps_at;
import sdfengine_bevy::noise::{hash, noise};

struct Snow {
    // Linear, with the depth of the layer in metres as the last part.
    color: vec4<f32>,
    // The plane of its untouched surface: the way up, and how far that is from the origin.
    top: vec4<f32>,
    // The first part is 1 for sand, and 0 for snow.
    sand: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> snow: Snow;

const ROUGHNESS: f32 = 0.9;
// What light turns into on its way through snow, and how much of it gets into the shade that way.
const THROUGH: vec3<f32> = vec3<f32>(0.42, 0.62, 0.95);
const GLOW: f32 = 0.10;
// How much of the light of the sky is missing at the bottom of a print.
const HIDDEN: f32 = 0.5;
// How uneven it is: the wide dents of a snowfall and the grains, as the tilt they give the surface, and their
// sizes in metres.
const DENTS: vec2<f32> = vec2<f32>(0.10, 0.55);
const GRAINS: vec2<f32> = vec2<f32>(0.16, 0.012);
// Crystals: their size in metres, how many of them glitter at a time, and how bright.
const CRYSTAL: f32 = 0.006;
const GLITTERS: f32 = 0.006;
const GLITTER: f32 = 1.5;
// What the wind made of sand: how much its ripples tilt the surface, and how far apart they are in metres.
const RIPPLES: vec2<f32> = vec2<f32>(0.16, 0.13);
// How much the colour of its grains differs, and its patches, and how big those are in metres.
const SPECKLES: f32 = 0.5;
const PATCHES: vec2<f32> = vec2<f32>(0.22, 0.7);

// How a random pattern tilts the surface.
fn tilt(p: vec3<f32>, wave: vec2<f32>) -> vec3<f32> {
    let q = p / wave.y;
    let here = noise(q);
    let step = 0.35;
    let slope = vec3(noise(q + vec3(step, 0.0, 0.0)), noise(q + vec3(0.0, step, 0.0)), noise(q + vec3(0.0, 0.0, step)));
    return (slope - here) / step * wave.x;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position;
    let shape = normalize(in.world_normal);
    let far = distance(view.world_position, p.xyz);
    let to_eye = (view.world_position - p.xyz) / far;
    // Grains that are smaller than a pixel would only flicker.
    let near = 1.0 - smoothstep(2.0, 9.0, far);
    var normal = shape - tilt(p.xyz, DENTS);
    if near > 0.0 {
        normal -= tilt(p.xyz, GRAINS) * near;
    }
    let is_sand = snow.sand.x > 0.5;
    let below = clamp((snow.top.w - dot(p.xyz, snow.top.xyz)) / snow.color.a, 0.0, 1.0);
    if is_sand && near > 0.0 {
        // They are gone where somebody trod, and on slopes.
        let even = near * (1.0 - smoothstep(0.02, 0.10, below)) * smoothstep(0.97, 0.998, dot(shape, snow.top.xyz));
        let bend = 2.4 * noise(p.xyz * 0.9) + 0.9 * noise(p.xyz * 3.1);
        let wave = (p.x * 0.8 + p.z * 0.6) / RIPPLES.y * 6.2832 + bend * 2.6;
        normal += vec3(0.8, 0.0, 0.6) * cos(wave) * RIPPLES.x * even;
    }
    normal = normalize(normal);
    let facing = max(dot(normal, to_eye), 0.0001);
    var color = snow.color.rgb;
    var through = THROUGH;
    var glow = GLOW;
    if is_sand {
        // Nothing shines through it.
        through = vec3(0.75);
        glow = 0.0;
        let grain = hash(floor(p.xyz / 0.0035)) - 0.5;
        let patches = noise(p.xyz / PATCHES.y) - 0.5;
        // Deeper down it is damp.
        color *= (1.0 + grain * SPECKLES * near) * (1.0 + patches * PATCHES.x * 2.0) * (1.0 - 0.3 * smoothstep(0.1, 0.8, below));
    }
    let shine = calculate_F0_dielectric(vec3(0.5));

    var input: LightingInput;
    input.layers[LAYER_BASE].NdotV = facing;
    input.layers[LAYER_BASE].N = normal;
    input.layers[LAYER_BASE].R = reflect(-to_eye, normal);
    input.layers[LAYER_BASE].perceptual_roughness = ROUGHNESS;
    input.layers[LAYER_BASE].roughness = perceptualRoughnessToRoughness(ROUGHNESS);
    input.P = p.xyz;
    input.V = to_eye;
    input.diffuse_color = color;
    input.metallic = 0.0;
    input.F0_dielectric = shine;
    input.F0_metallic = color;
    input.F_ab = F_AB(ROUGHNESS, facing);

    let sun = lights.directional_lights[0].direction_to_light.xyz;
    let sunny = directional_light(0u, &input, true);
    var shaded = 0.0;
    if dot(shape, sun) > 0.0 {
        let depth = (view.view_from_world * p).z;
        shaded = fetch_directional_shadow(0u, p, shape, depth, in.position.xy);
    }
    var light = sunny * shaded;
    let sky = 1.0 - HIDDEN * smoothstep(0.0, 1.0, below);
    light += ambient_light(p, normal, to_eye, facing, color, shine, ROUGHNESS, vec3(1.0)) * mix(through, vec3(1.0), sky);
    let lamps = lamps_at(p.xyz, shape, normal, to_eye, ROUGHNESS, in.position.xy);
    light += lamps.matte * color / 3.14159;
    // Sunlight that went into the snow comes out again nearby, blue, also where the sun doesn't get to.
    let strength = lights.directional_lights[0].color.rgb;
    light += strength * color * through * glow * sky * (1.0 - 0.7 * shaded * max(dot(normal, sun), 0.0)) / 3.14159;

    if near > 0.0 && shaded > 0.0 && !is_sand {
        // Each crystal points somewhere else, so others glitter as the camera moves.
        let crystal = floor(p.xyz / CRYSTAL);
        let turned = hash(crystal + floor(to_eye * 24.0) * 7.0);
        if turned > 1.0 - GLITTERS {
            light += strength * GLITTER * shaded * near * max(dot(normal, sun), 0.0);
        }
    }
    return apply_fog(fog, vec4(view.exposure * light, 1.0), p.xyz, view.world_position, in.position.xy);
}
