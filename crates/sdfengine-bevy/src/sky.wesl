// How to look something up in the image of the sky that the game gives us (`sky_image.rs`), and other sums with light. Shared by the
// mirrors and the materials.

const PI: f32 = 3.14159265;
// The size of that image. Below the sky are a few rows with the soft light that matte surfaces get, by the way they
// face. These must match sky_image.rs.
const MAP: vec2<f32> = vec2<f32>(1536.0, 784.0);
const SKY_ROWS: f32 = 768.0;

// Where a direction falls on it. It has all of them, also those down to the ocean.
fn sky_uv(dir: vec3<f32>) -> vec2<f32> {
    let around = atan2(dir.x, -dir.z) / (2.0 * PI) + 0.5;
    let down = acos(clamp(dir.y, -1.0, 1.0)) / PI;
    return vec2(around, clamp(down * SKY_ROWS, 0.5, SKY_ROWS - 0.5) / MAP.y);
}

// The same for the soft light on a matte surface that faces this way.
fn soft_uv(normal: vec3<f32>) -> vec2<f32> {
    let around = atan2(normal.x, -normal.z) / (2.0 * PI) + 0.5;
    let rows = MAP.y - SKY_ROWS;
    return vec2(around, (SKY_ROWS + 0.5 + (0.5 - 0.5 * clamp(normal.y, -1.0, 1.0)) * (rows - 1.0)) / MAP.y);
}

// Fits any amount of light into what a screen can show.
fn to_screen(light: vec3<f32>) -> vec3<f32> {
    return 1.0 - exp(-light);
}

fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    return select(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, color <= vec3(0.04045));
}
