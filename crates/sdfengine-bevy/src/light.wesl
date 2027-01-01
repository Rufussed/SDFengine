// What the sun and the lamps of a scene do to a surface, for the game's own materials. They are Bevy's lights, which
// `lamps.rs` sets up.

import bevy_pbr::render::mesh_view_bindings::{view, lights, clustered_lights};
import bevy_pbr::render::mesh_view_types::{POINT_LIGHT_FLAGS_SHADOWS_ENABLED_BIT, POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE};
import bevy_pbr::render::clustered_forward::{view_fragment_cluster_index, unpack_clusterable_object_index_ranges, get_clusterable_object_id};
import bevy_pbr::render::shadows::{fetch_point_shadow, fetch_spot_shadow};

// How strong the usual sun is. Several materials were made for that one and count their light in other units, so they
// divide by this.
const USUAL: f32 = 3.2;

// The direction from the scene towards the sun.
fn to_sun() -> vec3<f32> {
    return lights.directional_lights[0].direction_to_light.xyz;
}

// The colour of the sun, as bright as it is compared to the usual one. That one has the colour `usual`, which each
// material picked for itself.
fn sun_color(usual: vec3<f32>) -> vec3<f32> {
    let color = lights.directional_lights[0].color;
    return select(color.rgb / USUAL, usual, color.a > 0.0);
}

// The highlight of a light: how bright it is, compared to a white matte surface that faces the light.
fn highlight(normal: vec3<f32>, to_eye: vec3<f32>, to_light: vec3<f32>, roughness: f32) -> f32 {
    let half_way = normalize(to_eye + to_light);
    let n_h = max(dot(normal, half_way), 0.0);
    let n_v = max(dot(normal, to_eye), 0.05);
    let n_l = max(dot(normal, to_light), 0.0);
    let a = max(roughness * roughness, 0.02);
    let spread = n_h * n_h * (a * a - 1.0) + 1.0;
    let k = a * 0.5;
    let shadowing = (n_v * (1.0 - k) + k) * (n_l * (1.0 - k) + k);
    return a * a / (spread * spread) * n_l / (4.0 * shadowing);
}

// What all lamps together do, in the units of Bevy's sun.
struct Lamps {
    // What falls on the surface.
    matte: vec3<f32>,
    // Their highlights, as above.
    gleam: vec3<f32>,
}

// `shape` is the normal without the finer details, for the shadows. `pixel_at` is the position on the screen.
fn lamps_at(p: vec3<f32>, shape: vec3<f32>, normal: vec3<f32>, to_eye: vec3<f32>, roughness: f32, pixel_at: vec2<f32>) -> Lamps {
    var sum = Lamps(vec3(0.0), vec3(0.0));
    let view_z = (view.view_from_world * vec4(p, 1.0)).z;
    let ranges = unpack_clusterable_object_index_ranges(view_fragment_cluster_index(pixel_at, view_z, false));
    let first_spot = ranges.first_spot_light_index_offset;
    for (var i = ranges.first_point_light_index_offset; i < ranges.first_rect_light_index_offset; i++) {
        let id = get_clusterable_object_id(i);
        let lamp = &clustered_lights.data[id];
        let way = (*lamp).position_radius.xyz - p;
        let square = max(dot(way, way), 1e-4);
        let to_lamp = way / sqrt(square);
        if dot(normal, to_lamp) <= 0.0 || dot(shape, to_lamp) <= 0.0 { continue; }
        // It fades to nothing at the end of its range.
        let share = square * (*lamp).color_inverse_square_range.w;
        let fade = clamp(1.0 - share * share, 0.0, 1.0);
        var strength = fade * fade / square;
        if i >= first_spot {
            let at = (*lamp).light_custom_data;
            var ahead = vec3(at.x, sqrt(max(0.0, 1.0 - at.x * at.x - at.y * at.y)), at.y);
            if ((*lamp).flags & POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE) != 0u { ahead.y = -ahead.y; }
            let cone = clamp(dot(-ahead, to_lamp) * at.z + at.w, 0.0, 1.0);
            strength *= cone * cone;
        }
        if strength <= 0.0 { continue; }
        if ((*lamp).flags & POINT_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
            if i >= first_spot {
                strength *= fetch_spot_shadow(id, vec4(p, 1.0), shape, (*lamp).shadow_map_near_z, pixel_at);
            } else {
                strength *= fetch_point_shadow(id, vec4(p, 1.0), shape, pixel_at);
            }
        }
        let light = (*lamp).color_inverse_square_range.rgb * strength;
        sum.matte += light * dot(normal, to_lamp);
        sum.gleam += light * highlight(normal, to_eye, to_lamp, roughness);
    }
    return sum;
}
