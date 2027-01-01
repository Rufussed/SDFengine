// Draws the soot that a fireball leaves on what can't burn. `color` is the place in the mark, as a share of its radius.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import sdfengine_bevy::haze::under_water;
import sdfengine_bevy::light::sun_color;
import sdfengine_bevy::noise::noise;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.world_position.xyz;
    let out = length(in.color.xyz);
    let coarse = noise(p * 5.0);
    let fine = noise(p * 23.0);
    // Uneven, and thinner towards the edge.
    let thick = 1.0 - smoothstep(0.3, 0.95, out + (coarse - 0.5) * 0.5 + (fine - 0.5) * 0.2);
    let opacity = 0.94 * thick * (1.0 - smoothstep(0.85, 1.0, out));
    let black = vec3(0.011) * (0.5 + fine) * (0.5 + 0.7 * sun_color(vec3(1.0)));
    return vec4(under_water(black, distance(p, view.world_position)), opacity);
}
