mod physics;
mod piece;
mod render;
mod steer;

use bevy::{
    asset::AssetMetaCheck,
    camera::Exposure,
    core_pipeline::tonemapping::Tonemapping,
    input::touch::Touches,
    light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, GlobalAmbientLight},
    platform::collections::HashMap,
    prelude::*,
    render::{
        RenderPlugin,
        settings::{WgpuLimits, WgpuSettings},
    },
    window::PrimaryWindow,
};
use physics::{Shot, World as Physics};
use render::{
    MAX_MIRRORED, MirroredBox, PieceMaterial, PieceRenderPlugin, SkyMaterial, grid_image, sky_image,
};

const BALL_RADIUS: f32 = 3.0;
const BALL_SPEED: f32 = 250.0;
const BALL_RANGE: f32 = 1000.0;
const MOVE_SPEED: f32 = 25.0;
const CEILING: f32 = 400.0;
/// How close the camera can get to a wall. Smaller than the ball, so it fits through the holes.
const CAMERA_RADIUS: f32 = 1.5;
/// Distance from the camera to the point it turns around. At zero it turns on the spot.
/// Larger values orbit a point that far ahead.
const PIVOT_DISTANCE: f32 = 0.0;
/// A finger that moves less than this many pixels, for less than this many seconds, is a tap.
const TAP_SLOP: f32 = 12.0;
const TAP_TIME: f32 = 0.4;
/// Radians turned by dragging across the full height of the screen.
const TURN_PER_SCREEN: f32 = 1.6;
/// Average colour of the sky photograph along the horizon.
const HAZE: Color = Color::srgb(0.782, 0.799, 0.838);
const SUN_POSITION: Vec3 = Vec3::new(60.0, 110.0, 80.0);

/// x, z, width, height, depth and turn of each tower.
const TOWERS: [[f32; 6]; 8] = [
    [0.0, 0.0, 14.0, 70.0, 14.0, 0.1],
    [-30.0, -8.0, 12.0, 52.0, 16.0, -0.2],
    [28.0, -6.0, 16.0, 58.0, 12.0, 0.25],
    [-14.0, -42.0, 16.0, 84.0, 16.0, 0.0],
    [18.0, -46.0, 12.0, 74.0, 14.0, 0.5],
    [-52.0, -40.0, 14.0, 64.0, 14.0, 0.3],
    [54.0, -38.0, 14.0, 78.0, 14.0, -0.15],
    [2.0, -84.0, 18.0, 96.0, 16.0, 0.2],
];
/// Tints of the mirror glass.
const TOWER_COLORS: [Color; 8] = [
    Color::srgb(0.84, 0.87, 0.90), // silver
    Color::srgb(0.50, 0.68, 0.92), // blue
    Color::srgb(0.93, 0.76, 0.48), // gold
    Color::srgb(0.44, 0.80, 0.78), // teal
    Color::srgb(0.92, 0.62, 0.66), // rose
    Color::srgb(0.58, 0.82, 0.58), // green
    Color::srgb(0.72, 0.62, 0.92), // violet
    Color::srgb(0.90, 0.62, 0.46), // copper
];

#[derive(Resource, Default)]
struct Simulation(Physics);

/// The camera's rig: where it pivots, and which way it faces.
#[derive(Component)]
struct Pov {
    pivot: Vec3,
    yaw: f32,
    pitch: f32,
}

impl Pov {
    fn transform(&self) -> Transform {
        let rotation = Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        let back = rotation * Vec3::Z * PIVOT_DISTANCE;
        Transform::from_translation(self.pivot + back).with_rotation(rotation)
    }
}

#[derive(Component)]
struct Ball(Shot);

#[derive(Resource)]
struct SkyImage(Handle<Image>);

#[derive(Resource)]
struct BallLook(Handle<Mesh>, Handle<StandardMaterial>);

/// A tap, at this position on the screen.
#[derive(Message)]
struct Fire(Vec2);

/// What is on screen for one physics body.
struct Drawn {
    entity: Entity,
    version: u32,
    transform: Transform,
    material: Handle<PieceMaterial>,
}

/// The finger or mouse press being followed.
#[derive(Default)]
struct Press {
    /// Touch id, or `None` for the mouse.
    pointer: Option<u64>,
    active: bool,
    last: Vec2,
    moved: f32,
    seconds: f32,
}

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "SDFengine".into(),
                        canvas: Some("#game".into()),
                        fit_canvas_to_parent: true,
                        ..default()
                    }),
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: WgpuSettings {
                        limits: WgpuLimits {
                            // The sky is this wide. Every phone with WebGL2 can handle it, but
                            // Bevy's default for the web is 2048.
                            max_texture_dimension_2d: 4096,
                            ..WgpuSettings::default().limits
                        },
                        ..default()
                    }
                    .into(),
                    ..default()
                })
                .set(AssetPlugin {
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                }),
            PieceRenderPlugin,
        ))
        .insert_resource(ClearColor(HAZE))
        .insert_resource(DirectionalLightShadowMap { size: 2048 })
        .insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.75, 0.85, 1.0),
            brightness: 0.45,
            ..default()
        })
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .init_resource::<Simulation>()
        .add_message::<Fire>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (control, walk, fire, draw_balls, draw_pieces).chain(),
        )
        .add_systems(FixedUpdate, simulate)
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut simulation: ResMut<Simulation>,
    mut images: ResMut<Assets<Image>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
) {
    let sky = images.add(sky_image());
    commands.insert_resource(SkyImage(sky.clone()));

    for [x, z, width, height, depth, turn] in TOWERS {
        simulation
            .0
            .add_tower(x, z, Vec3::new(width, height, depth), turn);
    }

    let pov = Pov {
        pivot: Vec3::new(0.0, 32.0, 95.0),
        yaw: 0.0,
        pitch: -0.05,
    };
    commands.spawn((
        Camera3d::default(),
        Projection::from(PerspectiveProjection {
            fov: 1.05,
            far: 3000.0,
            ..default()
        }),
        // Plain colours, matching what the piece shader writes.
        Tonemapping::None,
        Exposure { ev100: 0.0 },
        Msaa::Off,
        DistanceFog {
            color: HAZE,
            falloff: FogFalloff::Linear {
                start: 200.0,
                end: 900.0,
            },
            ..default()
        },
        pov.transform(),
        pov,
        // Moves with the camera, so it always surrounds it.
        children![(
            Mesh3d(meshes.add(Cuboid::from_length(100.0))),
            MeshMaterial3d(sky_materials.add(SkyMaterial { sky })),
        )],
    ));

    commands.spawn((
        DirectionalLight {
            color: Color::srgb(1.0, 0.95, 0.85),
            illuminance: 3.2,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 1,
            minimum_distance: 1.0,
            maximum_distance: 600.0,
            ..default()
        }
        .build(),
        Transform::from_translation(SUN_POSITION).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(20000.0, 20000.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.50, 0.56, 0.48),
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        })),
    ));

    commands.insert_resource(BallLook(
        meshes.add(Sphere::new(BALL_RADIUS)),
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.90, 0.16, 0.10),
            perceptual_roughness: 0.6,
            ..default()
        }),
    ));
}

/// Drag to turn the camera, tap to fire.
fn control(
    mut press: Local<Press>,
    touches: Res<Touches>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut pov: Single<&mut Pov>,
    mut shots: MessageWriter<Fire>,
) {
    if !press.active {
        if let Some(touch) = touches.iter_just_pressed().next() {
            *press = Press {
                pointer: Some(touch.id()),
                active: true,
                last: touch.position(),
                ..default()
            };
        } else if buttons.just_pressed(MouseButton::Left)
            && let Some(cursor) = window.cursor_position()
        {
            *press = Press {
                active: true,
                last: cursor,
                ..default()
            };
        }
    }
    if !press.active {
        return;
    }

    let (position, released, cancelled) = match press.pointer {
        Some(id) => (
            touches.get_pressed(id).map(|t| t.position()),
            touches.just_released(id),
            touches.just_canceled(id) || touches.get_pressed(id).is_none(),
        ),
        None => (
            window.cursor_position(),
            buttons.just_released(MouseButton::Left),
            !buttons.pressed(MouseButton::Left),
        ),
    };
    let position = position.unwrap_or(press.last);
    let delta = position - press.last;
    press.last = position;
    press.moved += delta.length();
    press.seconds += time.delta_secs();

    if press.moved > TAP_SLOP {
        // The scene follows the finger.
        let turn = delta * TURN_PER_SCREEN / window.height().max(1.0);
        pov.yaw += turn.x;
        pov.pitch = (pov.pitch + turn.y).clamp(-1.5, 1.5);
    }
    if released && press.moved <= TAP_SLOP && press.seconds <= TAP_TIME {
        shots.write(Fire(press.last));
    }
    if released || cancelled {
        press.active = false;
    }
}

/// Flies the camera while the on-screen buttons are held. Forward is wherever it looks.
fn walk(camera: Single<(&mut Pov, &mut Transform)>, simulation: Res<Simulation>, time: Res<Time>) {
    let (mut pov, mut transform) = camera.into_inner();
    let held = steer::direction().normalize_or_zero();
    let heading = pov.transform().rotation * Vec3::new(held.x, 0.0, -held.y);
    // Capped so that a slow frame can't step through a wall.
    let step = heading * MOVE_SPEED * time.delta_secs().min(0.05);
    // Checked even when standing still, because towers can fall on the camera.
    pov.pivot = simulation.0.push_out(pov.pivot + step, CAMERA_RADIUS);
    pov.pivot.y = pov.pivot.y.min(CEILING);
    *transform = pov.transform();
}

/// Launches a ball from the camera towards whatever is under the tapped point.
fn fire(
    mut shots: MessageReader<Fire>,
    mut commands: Commands,
    look: Res<BallLook>,
    camera: Single<(&Camera, &Transform), With<Pov>>,
) {
    let (camera, transform) = *camera;
    for Fire(tapped) in shots.read() {
        let Ok(ray) = camera.viewport_to_world(&GlobalTransform::from(*transform), *tapped) else {
            continue;
        };
        let shot = Shot::new(
            transform.translation,
            *ray.direction,
            BALL_RADIUS,
            BALL_RANGE,
        );
        commands.spawn((
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_translation(shot.position()),
            Ball(shot),
        ));
    }
}

fn simulate(
    mut simulation: ResMut<Simulation>,
    mut balls: Query<(Entity, &mut Ball)>,
    mut commands: Commands,
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (entity, mut ball) in &mut balls {
        simulation.0.advance_shot(&mut ball.0, BALL_SPEED * dt);
        if ball.0.finished() {
            commands.entity(entity).despawn();
        }
    }
    simulation.0.step(dt);
}

fn draw_balls(mut balls: Query<(&Ball, &mut Transform)>, time: Res<Time<Fixed>>) {
    let ahead = BALL_SPEED * time.overstep().as_secs_f32();
    for (ball, mut transform) in &mut balls {
        transform.translation = ball.0.position() + ball.0.dir * ahead;
    }
}

/// Keeps one entity per physics body, re-uploading its grid only when it has been cut.
fn draw_pieces(
    sky: Res<SkyImage>,
    mut drawn: Local<HashMap<u32, Drawn>>,
    simulation: Res<Simulation>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<PieceMaterial>>,
) {
    let bodies = &simulation.0.bodies;
    let mut changed = false;
    drawn.retain(|id, drawn| {
        let alive = bodies.iter().any(|b| b.id == *id);
        if !alive {
            commands.entity(drawn.entity).despawn();
            changed = true;
        }
        alive
    });
    for body in bodies {
        let centre = body.position + body.rotation * body.piece.box_centre();
        let transform = Transform::from_translation(centre).with_rotation(body.rotation);
        if let Some(drawn) = drawn.get_mut(&body.id)
            && drawn.version == body.version
        {
            if drawn.transform != transform {
                drawn.transform = transform;
                commands.entity(drawn.entity).insert(transform);
                changed = true;
            }
            continue;
        }

        changed = true;
        let material = materials.add(PieceMaterial::new(
            &body.piece,
            images.add(grid_image(&body.piece)),
            sky.0.clone(),
            tower_color(body.tower),
            SUN_POSITION.normalize(),
        ));
        let entity = drawn
            .get(&body.id)
            .map_or_else(|| commands.spawn_empty().id(), |drawn| drawn.entity);
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(body.piece.size()))),
            MeshMaterial3d(material.clone()),
            transform,
        ));
        drawn.insert(
            body.id,
            Drawn {
                entity,
                version: body.version,
                transform,
                material,
            },
        );
    }

    // The towers mirror each other, so when one moves they all need to know.
    if changed {
        let mut biggest: Vec<_> = bodies.iter().collect();
        biggest.sort_by(|a, b| b.piece.mass.total_cmp(&a.piece.mass));
        let boxes: Vec<MirroredBox> = biggest
            .into_iter()
            .take(MAX_MIRRORED)
            .map(|body| MirroredBox {
                centre: drawn[&body.id].transform.translation.extend(0.0),
                half_size: (body.piece.size() * 0.5).extend(0.0),
                rotation: Vec4::from(body.rotation),
                color: tower_color(body.tower).to_linear().to_vec4(),
            })
            .collect();
        for drawn in drawn.values() {
            if let Some(mut material) = materials.get_mut(&drawn.material) {
                material.reflect(&boxes);
            }
        }
    }
}

fn tower_color(tower: u32) -> Color {
    TOWER_COLORS[tower as usize % TOWER_COLORS.len()]
}
