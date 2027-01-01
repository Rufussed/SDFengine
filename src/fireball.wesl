// The fireball: flames that stream back from the way it flies, around a bright middle. The mesh is a ball that is
// 1.5 times as big as the solid part, and every ray collects the light of the flames in it.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import sdfengine_bevy::noise::noise;

const STEPS: i32 = 10;
// The radius of the solid part, where the mesh has 1.
const CORE: f32 = 0.66;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Everything here is in the ball's own space, where it has a radius of 1 and flies along -z.
    let m = mesh_functions::get_world_from_local(in.instance_index);
    let size = dot(m[0].xyz, m[0].xyz);
    let entry = in.world_position.xyz - m[3].xyz;
    let p = vec3(dot(m[0].xyz, entry), dot(m[1].xyz, entry), dot(m[2].xyz, entry)) / size;
    let ray = normalize(in.world_position.xyz - view.world_position);
    let d = normalize(vec3(dot(m[0].xyz, ray), dot(m[1].xyz, ray), dot(m[2].xyz, ray)));
    let t = globals.time;

    let length_inside = max(-2.0 * dot(p, d), 0.0);
    let stride = length_inside / f32(STEPS);
    var light = vec3(0.0);
    var clear = 1.0;
    for (var i = 0; i < STEPS; i++) {
        let q = p + d * stride * (f32(i) + 0.5);
        // The pattern streams back and rolls as it goes.
        let flow = q * vec3(3.2, 3.2, 1.7) - vec3(0.0, t * 1.1, t * 6.0);
        let rough = 0.62 * noise(flow) + 0.38 * noise(flow * 2.4 + vec3(5.0, t * 1.7, 0.0));
        // Tongues reach further out at the back than at the front.
        let reach = CORE + 0.34 * (0.4 + 0.6 * smoothstep(-0.8, 0.8, q.z));
        let depth = reach - length(q) - (1.0 - rough) * 0.42;
        let dense = smoothstep(0.0, 0.42, depth);
        if dense <= 0.0 {
            continue;
        }
        let heat = clamp(dense * 0.8 + (rough - 0.5) * 0.9, 0.0, 1.0);
        let color = mix(vec3(0.95, 0.13, 0.01), mix(vec3(1.0, 0.45, 0.05), vec3(1.0, 0.9, 0.55), smoothstep(0.55, 1.0, heat)), smoothstep(0.1, 0.6, heat));
        let stops = 1.0 - exp(-dense * stride * 3.2);
        light += clear * stops * color * 1.5;
        clear *= 1.0 - stops;
    }
    // Never quite solid.
    let opacity = (1.0 - clear) * 0.85;
    return vec4(light, opacity);
}
