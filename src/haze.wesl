// The haze that everything fades into while the camera is under water. `water_view.rs` sets it up as the
// fog of the camera, which Bevy's own materials know about. This is for all the others.

import bevy_pbr::render::mesh_view_bindings::fog;
import bevy_pbr::render::mesh_view_types::FOG_MODE_EXPONENTIAL;

// What a colour on the screen turns into over some metres of water, if the camera is in any.
fn under_water(color: vec3<f32>, far: f32) -> vec3<f32> {
    // The fog above the water is of another kind.
    if fog.mode != FOG_MODE_EXPONENTIAL { return color; }
    return mix(color, fog.base_color.rgb, fog.base_color.a * (1.0 - exp(-far * fog.be.x)));
}
