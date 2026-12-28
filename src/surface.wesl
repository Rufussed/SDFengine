// Draws the materials that come with a GLB file: colour, roughness, metalness, glow and normals, each as
// a number or an image. What is carved has no texture mapping, so images are laid on from three sides,
// and blended where a surface faces between two of them. src/surfaces.rs packs all this.

import sdfengine::sky::srgb_to_linear;

struct Surface {
    // Linear, with the opacity as the last part.
    color: vec4<f32>,
    // The light it gives off, and how strongly its normal map counts.
    glow: vec4<f32>,
    // Metalness, roughness, and how many metres wide and tall an image is.
    numbers: vec4<f32>,
    // Which images hold its colour, its normals with roughness and metalness, and its glow. -1 for none.
    // The last part is 1, or 0 if the game has a look of its own for this.
    layers: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(6) var images: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var image_sampler: sampler;

// What a material is like at one point.
struct Sample {
    color: vec3<f32>,
    opacity: f32,
    glow: vec3<f32>,
    metallic: f32,
    roughness: f32,
    normal: vec3<f32>,
}

// `at` is in metres, and `blur` is the size of the pixel on the surface.
fn sample_surface(surface: Surface, at: vec3<f32>, normal: vec3<f32>, blur: f32) -> Sample {
    var found = Sample(vec3(1.0), 1.0, vec3(1.0), 1.0, 1.0, normal);
    if max(surface.layers.x, max(surface.layers.y, surface.layers.z)) >= 0.0 {
        found = sample_images(surface, at, normal, blur);
    }
    found.color *= surface.color.rgb;
    found.opacity *= surface.color.a;
    found.glow *= surface.glow.rgb;
    found.metallic *= surface.numbers.x;
    found.roughness = clamp(found.roughness * surface.numbers.y, 0.05, 1.0);
    return found;
}

fn sample_images(surface: Surface, at: vec3<f32>, normal: vec3<f32>, blur: f32) -> Sample {
    let size = surface.numbers.zw;
    let texels = vec2<f32>(textureDimensions(images).xy) / size;
    let level = log2(max(blur * max(texels.x, texels.y), 1.0));
    var share = pow(abs(normal), vec3(6.0));
    share /= share.x + share.y + share.z;
    // Most surfaces face one way, and then one look at the images is enough.
    share = max(share - 0.04, vec3(0.0));
    share /= share.x + share.y + share.z;

    var color = vec4(0.0);
    var detail = vec2(0.0);
    var glow = vec3(0.0);
    var bump = vec3(0.0);
    for (var axis = 0; axis < 3; axis++) {
        if share[axis] == 0.0 {
            continue;
        }
        // Which way the image goes on this side, seen from outside. Nothing is mirrored, and up is up.
        let side = select(-1.0, 1.0, normal[axis] >= 0.0);
        var right = vec3(side, 0.0, 0.0);
        var up = vec3(0.0, 1.0, 0.0);
        if axis == 0 {
            right = vec3(0.0, 0.0, -side);
        } else if axis == 1 {
            right = vec3(1.0, 0.0, 0.0);
            up = vec3(0.0, 0.0, -side);
        }
        let uv = vec2(dot(at, right), -dot(at, up)) / size;
        if surface.layers.x >= 0.0 {
            color += textureSampleLevel(images, image_sampler, uv, i32(surface.layers.x), level) * share[axis];
        }
        if surface.layers.y >= 0.0 {
            let texel = textureSampleLevel(images, image_sampler, uv, i32(surface.layers.y), level);
            detail += texel.zw * share[axis];
            // 128 of 255 is straight ahead.
            let tilt = texel.xy * 2.0 - 1.004;
            bump += (right * tilt.x + up * tilt.y) * share[axis];
        }
        if surface.layers.z >= 0.0 {
            glow += textureSampleLevel(images, image_sampler, uv, i32(surface.layers.z), level).rgb * share[axis];
        }
    }

    var found = Sample(vec3(1.0), 1.0, vec3(1.0), 1.0, 1.0, normal);
    if surface.layers.x >= 0.0 {
        found.color = srgb_to_linear(color.rgb);
        found.opacity = color.a;
    }
    if surface.layers.y >= 0.0 {
        found.roughness = detail.x;
        found.metallic = detail.y;
        found.normal = normalize(normal + bump * surface.glow.a);
    }
    if surface.layers.z >= 0.0 {
        found.glow = srgb_to_linear(glow);
    }
    return found;
}

// How much a surface reflects of what is in the mirrored direction, by Karis' approximation.
fn reflected(color: vec3<f32>, metallic: f32, roughness: f32, facing: f32) -> vec3<f32> {
    let straight = mix(vec3(0.04), color, metallic);
    let r = roughness * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    let a = min(r.x * r.x, exp2(-9.28 * facing)) * r.x + r.y;
    let share = vec2(-1.04, 1.04) * a + r.zw;
    return straight * share.x + share.y;
}

// The highlight of the sun: how bright it is, compared to a white matte surface that faces the sun.
fn highlight(normal: vec3<f32>, to_eye: vec3<f32>, to_sun: vec3<f32>, roughness: f32) -> f32 {
    let half_way = normalize(to_eye + to_sun);
    let n_h = max(dot(normal, half_way), 0.0);
    let n_v = max(dot(normal, to_eye), 0.05);
    let n_l = max(dot(normal, to_sun), 0.0);
    let a = max(roughness * roughness, 0.02);
    let spread = n_h * n_h * (a * a - 1.0) + 1.0;
    let k = a * 0.5;
    let shadowing = (n_v * (1.0 - k) + k) * (n_l * (1.0 - k) + k);
    return a * a / (spread * spread) * n_l / (4.0 * shadowing);
}
