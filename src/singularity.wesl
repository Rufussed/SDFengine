// The singularityLauncher's ball: a black hole with white arms that swirl into it.

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import sdfengine_bevy::noise::noise;

const TAU: f32 = 6.2831853;
// How many arms wind around the ball.
const ARMS: f32 = 3.0;
// How tightly they are wound.
const TWIST: f32 = 3.5;
// How often the whole pattern turns around, per second.
const SPIN: f32 = 3.0;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // The place on the ball in its own space, where it flies along -z. One pole faces whoever fired
    // it, and the arms wind around both.
    let turn = mesh_functions::get_world_from_local(in.instance_index);
    let normal = normalize(in.world_normal);
    let still = normalize(vec3(dot(normal, turn[0].xyz), dot(normal, turn[1].xyz), dot(normal, turn[2].xyz)));
    let t = globals.time;

    // Everything below uses the turned place, so that arms, bends and all spin as one.
    let angle = TAU * fract(SPIN * t);
    let n = vec3(
        still.x * cos(angle) - still.y * sin(angle),
        still.x * sin(angle) + still.y * cos(angle),
        still.z,
    );

    // Drifting noise bends the arms, so that they curl like smoke and never look the same twice.
    let bend = noise(n * 2.5 + vec3(0.0, 0.0, t * 0.9)) + 0.5 * noise(n * 6.0 - vec3(t * 1.3, 0.0, 0.0)) - 0.75;
    // 0 at the poles and 1 around the middle.
    let away = length(n.xy);
    let phase = ARMS * atan2(n.y, n.x) + TWIST * log(away + 0.05) * 2.0 + 4.0 * bend;
    let wave = 0.5 + 0.5 * sin(phase);
    let arms = pow(wave, 5.0) + 0.35 * pow(0.5 + 0.5 * sin(phase * 2.0 + 9.0 * bend), 8.0);
    // Ragged brightness along the arms, and a black eye at the poles that they vanish into.
    let ragged = 0.45 + 0.75 * noise(n * 9.0 + vec3(0.0, t * 2.0, 0.0));
    let eye = smoothstep(0.10, 0.34, away);

    // A thin bright rim, so that the ball stands out from dark buildings.
    let facing = saturate(dot(normal, normalize(view.world_position - in.world_position.xyz)));
    let rim = 0.5 * pow(1.0 - facing, 4.0);
    return vec4(vec3(saturate(arms * ragged * eye + rim)), 1.0);
}
