//! The scenes, and going from one to the next.

use crate::{
    camera::{self, Pov},
    city::{self, OnScreen, SceneLook, SceneObject, Simulation},
    controls,
    render::MirroredBox,
    water_view::Flood,
};
use bevy::{
    asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*, render::render_resource::Face,
};
use sdfengine_core::{
    flip::Flip,
    level::{BoxShape, Cut, Finish, Level, Visual},
    physics::World as Physics,
    water_simple::Water,
};

enum Scene {
    /// The city built from `TOWERS`.
    Towers,
    /// The contents of a GLB file. `docs/blender-naming.md` says how to make one.
    Glb(&'static [u8]),
}

/// The Next button goes through these in order, and then starts again. The number keys go straight
/// to one: 1 is the first, and 0 the tenth. The sixth and the eighth are the same as the fifth and the seventh: they are
/// left over from comparing kinds of water.
const SCENES: [Scene; 10] = [
    Scene::Towers,
    Scene::Glb(include_bytes!("../assets/scenes/scene2.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene3.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene4.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene5.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene5.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene7.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene7.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene9.glb")),
    Scene::Glb(include_bytes!("../assets/scenes/scene10.glb")),
];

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

const GROUND_COLOR: Color = Color::srgb(0.50, 0.56, 0.48);

pub struct ScenesPlugin;

impl Plugin for ScenesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            change_scene.before(camera::fly).before(city::draw_pieces),
        );
    }
}

/// The number keys in order, with 0 as the tenth, each in the row above the letters and on the number pad.
const NUMBER_KEYS: [[KeyCode; 2]; 10] = [
    [KeyCode::Digit1, KeyCode::Numpad1],
    [KeyCode::Digit2, KeyCode::Numpad2],
    [KeyCode::Digit3, KeyCode::Numpad3],
    [KeyCode::Digit4, KeyCode::Numpad4],
    [KeyCode::Digit5, KeyCode::Numpad5],
    [KeyCode::Digit6, KeyCode::Numpad6],
    [KeyCode::Digit7, KeyCode::Numpad7],
    [KeyCode::Digit8, KeyCode::Numpad8],
    [KeyCode::Digit9, KeyCode::Numpad9],
    [KeyCode::Digit0, KeyCode::Numpad0],
];

/// The index in `SCENES` that a number key was just pressed for. Keys without a scene do nothing.
fn chosen_scene(keys: &ButtonInput<KeyCode>) -> Option<usize> {
    NUMBER_KEYS
        .iter()
        .take(SCENES.len())
        .position(|&pair| keys.any_just_pressed(pair))
}

/// Loads the first scene when the game starts, the next one when the page asks for it, and any
/// other when its number key is pressed. The key of the scene that is showing starts it afresh.
fn change_scene(
    mut current: Local<Option<usize>>,
    keys: Res<ButtonInput<KeyCode>>,
    old: Query<Entity, With<SceneObject>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut simulation: ResMut<Simulation>,
    mut look: ResMut<SceneLook>,
    mut on_screen: ResMut<OnScreen>,
    mut flood: ResMut<Flood>,
    mut pov: Single<&mut Pov>,
) {
    let chosen = chosen_scene(&keys).or_else(|| controls::take_scene(SCENES.len()));
    let next = match (*current, chosen) {
        (None, chosen) => chosen.unwrap_or(0),
        (Some(_), Some(chosen)) => chosen,
        (Some(shown), None) if controls::take_next_scene() => (shown + 1) % SCENES.len(),
        (Some(_), None) => return,
    };
    *current = Some(next);

    for entity in &old {
        commands.entity(entity).despawn();
    }
    on_screen.0.clear();
    **pov = Pov::default();

    let mut problems = Vec::new();
    *flood = Flood::default();
    (simulation.0, *look) = match SCENES[next] {
        Scene::Towers => {
            commands.spawn((
                Mesh3d(meshes.add(Plane3d::default().mesh().size(20000.0, 20000.0))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: GROUND_COLOR,
                    perceptual_roughness: 1.0,
                    reflectance: 0.0,
                    ..default()
                })),
                SceneObject,
            ));
            build_towers()
        }
        Scene::Glb(bytes) => {
            let mut level = Level::from_glb(bytes).unwrap_or_else(|problem| Level {
                problems: vec![format!("This scene can't be read: {problem}")],
                ..default()
            });
            for visual in &level.visuals {
                commands.spawn((
                    Mesh3d(meshes.add(visual_mesh(visual))),
                    MeshMaterial3d(materials.add(visual_material(visual))),
                    SceneObject,
                ));
            }
            info!(
                "Scene {}: {} carvable, {} solid, {} drawn as modelled",
                next + 1,
                level.carvables.len(),
                level.solids.len(),
                level.visuals.len(),
            );
            problems.clone_from(&level.problems);
            if let Some((position, ahead)) = level.start {
                **pov = Pov::looking(position, ahead);
            }
            let spaces = std::mem::take(&mut level.water);
            let (simple, cell) = (level.simple_water, level.water_cell);
            let (physics, look) = build_level(level);
            if !spaces.is_empty() {
                let made = if simple {
                    Water::new(&spaces, &physics).map(|water| flood.simple = Some(water))
                } else {
                    Flip::new(&spaces, &physics, cell).map(|water| flood.complex = Some(water))
                };
                if let Err(problem) = made {
                    problems.push(problem.into());
                }
            }
            (physics, look)
        }
    };
    controls::show_problems(&problems.join("\n"));
}

fn build_towers() -> (Physics, SceneLook) {
    let mut physics = Physics::default();
    for [x, z, width, height, depth, turn] in TOWERS {
        physics.add_tower(x, z, Vec3::new(width, height, depth), turn);
    }
    let look = SceneLook {
        tints: TOWER_COLORS.map(Some).to_vec(),
        ..default()
    };
    (physics, look)
}

fn build_level(mut level: Level) -> (Physics, SceneLook) {
    let mut look = SceneLook::default();
    let physics = Physics::from_level(&mut level);
    for carvable in level.carvables {
        look.tubes.push(if carvable.mesh.is_some() {
            Vec3::ZERO
        } else if carvable.finish == Finish::Stone {
            carvable.shape.size
        } else {
            tube(&carvable.shape, &level.cuts)
        });
        let tint = coded_color(carvable.color, carvable.finish);
        look.tints.push(carvable.visible.then_some(tint));
        look.insides.push(carvable.inside.map(|inside| {
            // There is no mirror on the inside.
            let finish = match inside.finish {
                Finish::Glass => Finish::Plain,
                other => other,
            };
            coded_color(inside.color, finish)
        }));
    }
    for visual in level.visuals {
        let Some(shape) = visual.mirrored else {
            continue;
        };
        look.mirrored.push(MirroredBox {
            centre: shape.centre.extend(0.0),
            half_size: (shape.size * 0.5).extend(0.0),
            rotation: Vec4::from(shape.rotation),
            color: visual.surface.color.extend(0.0),
        });
    }
    (physics, look)
}

/// The alpha says what else there is to draw than the colour. See [`SceneLook::tints`].
fn coded_color(color: Vec3, finish: Finish) -> Color {
    let alpha = match finish {
        Finish::Plain => city::PLAIN_ALPHA,
        Finish::Concrete => 0.0,
        Finish::Stone => city::STONE_ALPHA,
        Finish::Glass => 1.0,
    };
    Color::linear_rgba(color.x, color.y, color.z, alpha)
}

/// Describes a round tower to the shader, with the hole down its middle if it has one.
fn tube(shape: &BoxShape, cuts: &[Cut]) -> Vec3 {
    if !shape.round {
        return Vec3::ZERO;
    }
    let radius = shape.size.x * 0.5;
    let round = cuts.iter().filter(|cut| cut.mesh.is_none());
    let inside = round.map(|cut| &cut.shape).find(|cut| {
        let apart = shape.rotation.inverse() * (cut.centre - shape.centre);
        cut.round && Vec2::new(apart.x, apart.z).length() < 0.1 && cut.size.x < shape.size.x
    });
    // Without a hole, nothing is as far down as this.
    inside.map_or(Vec3::new(radius, radius, -1e3), |cut| {
        let apart = shape.rotation.inverse() * (cut.centre - shape.centre);
        let floor = apart.y - cut.size.y * 0.5 + shape.size.y * 0.5;
        Vec3::new(radius, cut.size.x * 0.5, floor)
    })
}

fn visual_mesh(visual: &Visual) -> Mesh {
    let normals: Vec<[f32; 3]> = visual.normals.iter().map(Vec3::to_array).collect();
    let positions: Vec<[f32; 3]> = visual.positions.iter().map(Vec3::to_array).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

fn visual_material(visual: &Visual) -> StandardMaterial {
    let surface = visual.surface;
    let [r, g, b] = surface.color.to_array();
    StandardMaterial {
        base_color: Color::linear_rgb(r, g, b),
        metallic: surface.metallic,
        perceptual_roughness: surface.roughness,
        double_sided: surface.double_sided,
        cull_mode: (!surface.double_sided).then_some(Face::Back),
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_keys_choose_scenes() {
        for (index, pair) in NUMBER_KEYS.into_iter().enumerate() {
            for key in pair {
                let mut keys = ButtonInput::default();
                assert_eq!(chosen_scene(&keys), None);
                keys.press(key);
                assert_eq!(chosen_scene(&keys), (index < SCENES.len()).then_some(index));
                // Holding the key down doesn't load the scene again.
                keys.clear();
                assert_eq!(chosen_scene(&keys), None);
            }
        }
    }
}
