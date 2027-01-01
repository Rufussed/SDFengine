// Random patterns in space, shared by several shaders.

// A random value from 0 to 1 for a point.
fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

// Smooth random values between 0 and 1, changing over a distance of about 1.
fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let e = vec2(0.0, 1.0);
    let low = mix(
        mix(hash(i), hash(i + e.yxx), u.x),
        mix(hash(i + e.xyx), hash(i + e.yyx), u.x),
        u.y,
    );
    let high = mix(
        mix(hash(i + e.xxy), hash(i + e.yxy), u.x),
        mix(hash(i + e.xyy), hash(i + e.yyy), u.x),
        u.y,
    );
    return mix(low, high, u.z);
}
