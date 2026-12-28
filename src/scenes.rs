//! The scenes, and going from one to the next.

use crate::{
    camera::{self, Pov},
    city::{self, OnScreen, SceneLook, SceneObject, Simulation},
    controls, files,
    render::MirroredBox,
    sky::SkyShine,
    surfaces::{Pictures, Stack, SurfaceUniform},
    water_view::Flood,
};
use bevy::{
    asset::RenderAssetUsages,
    input::keyboard::{Key, KeyboardInput},
    light::EnvironmentMapLight,
    mesh::PrimitiveTopology,
    prelude::*,
};
use sdfengine_core::{
    fade::FadeRule,
    flip::Flip,
    level::{BoxShape, Cut, Finish, Level, Visual},
    physics::World as Physics,
    surface::Surface,
    water_simple::Water,
};

enum Scene {
    /// The city built from `TOWERS`.
    Towers,
    /// A GLB file in `assets/scenes`. `docs/blender-naming.md` says how to make one. It is read when the
    /// scene opens, so changing one needs no new build.
    Glb(&'static str),
}

/// In the castles, debris fades if it is less than half a block of 4 x 2 x 2 m, which is 16 cubic metres.
const CASTLES: FadeRule = FadeRule::under(8.0);
/// Whatever falls off a skyscraper is bigger. This still leaves the biggest lumps of rubble.
const SKYSCRAPERS: FadeRule = FadeRule::under(12.0);

/// The Next button goes through these in order, and then starts again. The number keys go straight
/// to one: 1 is the first. Each comes with its fade rule, which counts if its file has none of its own.
const SCENES: [(Scene, FadeRule); 10] = [
    (Scene::Towers, SKYSCRAPERS),
    (Scene::Glb("scene2.glb"), FadeRule::USUAL),
    (Scene::Glb("scene3.glb"), SKYSCRAPERS),
    (Scene::Glb("scene4.glb"), SKYSCRAPERS),
    (Scene::Glb("scene5.glb"), FadeRule::USUAL),
    (Scene::Glb("scene6.glb"), FadeRule::USUAL),
    (Scene::Glb("scene7.glb"), CASTLES),
    (Scene::Glb("scene8.glb"), FadeRule::USUAL),
    (Scene::Glb("scene9.glb"), CASTLES),
    (Scene::Glb("scene10.glb"), FadeRule::USUAL),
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
        app.init_resource::<Showing>().add_systems(
            Update,
            (choose_scene, change_scene)
                .chain()
                .before(camera::fly)
                .before(city::draw_pieces),
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            // A file can be named when the game is started.
            if let Some(path) = std::env::args_os().nth(1) {
                files::open(path.as_ref());
            }
            app.add_systems(Update, open_dropped.before(choose_scene))
                .add_systems(
                    Update,
                    follow_changes.after(choose_scene).before(change_scene),
                );
        }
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

/// Whether Ctrl or Cmd is held. With those, + and - zoom the web page and mean nothing to the game.
pub fn ctrl_held(keys: &ButtonInput<KeyCode>) -> bool {
    const CTRL: [KeyCode; 4] = [
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ];
    // In a slow frame it can already be up again when the other key is looked at.
    keys.any_pressed(CTRL) || keys.any_just_released(CTRL)
}

/// How many scenes a key press goes forward: 1 for +, -1 for -, and 0 for any other key. This goes by
/// what the key types, since + and - are in different places on different keyboards.
pub fn scene_step(press: &KeyboardInput, keys: &ButtonInput<KeyCode>) -> isize {
    if ctrl_held(keys) || press.repeat || !press.state.is_pressed() {
        return 0;
    }
    match &press.logical_key {
        Key::Character(typed) if typed == "+" => 1,
        Key::Character(typed) if typed == "-" => -1,
        _ => 0,
    }
}

/// The index in `SCENES` that is this many scenes further, going round at both ends.
fn stepped(shown: usize, step: isize) -> usize {
    shown.wrapping_add_signed(step.rem_euclid(SCENES.len() as isize)) % SCENES.len()
}

/// One of the scenes that the game can show.
#[derive(Clone, PartialEq, Debug)]
enum Choice {
    /// By its index in `SCENES`.
    Listed(usize),
    /// By the path of a file that the player opened.
    Opened(String),
}

impl Choice {
    /// The path of its file, for [`files::request`]. The towers have none.
    fn path(&self) -> Option<String> {
        match self {
            Self::Listed(index) => match SCENES[*index].0 {
                Scene::Towers => None,
                Scene::Glb(file) => Some(files::listed(file)),
            },
            Self::Opened(path) => Some(path.clone()),
        }
    }

    /// The fade rule, unless its file has its own. An opened file that is called the same as one of the
    /// game's is taken for a new version of that.
    fn fade_rule(&self) -> FadeRule {
        match self {
            Self::Listed(index) => SCENES[*index].1,
            Self::Opened(path) => {
                let mut known = SCENES.iter();
                let same = known.find(
                    |(scene, _)| matches!(scene, Scene::Glb(file) if *file == files::name(path)),
                );
                same.map_or(FadeRule::USUAL, |(_, rule)| *rule)
            }
        }
    }

    /// What it is called in messages.
    fn title(&self) -> String {
        match self {
            Self::Listed(index) => format!("Scene {}", index + 1),
            Self::Opened(path) => files::name(path).to_owned(),
        }
    }

    /// The scene that is this many further. An opened file comes before the first one.
    fn stepped(&self, step: isize) -> Self {
        Self::Listed(match self {
            Self::Listed(index) => stepped(*index, step),
            Self::Opened(_) => stepped(0, step - isize::from(step > 0)),
        })
    }
}

/// The scene that is showing, or on its way.
#[derive(Resource, Default)]
struct Showing {
    scene: Option<Choice>,
    /// How often one was chosen.
    chosen: u32,
    /// Whether it was chosen but isn't there yet.
    waiting: bool,
    /// Whether what arrives is a new version of the file that is showing.
    again: bool,
}

/// Opens the first scene when the game starts, the next one when the page asks for it or + is
/// pressed, the one before for -, and any other when its number key is pressed. The key of the scene
/// that is showing starts it afresh, and so does Enter. The player can also open a file.
fn choose_scene(
    keys: Res<ButtonInput<KeyCode>>,
    mut presses: MessageReader<KeyboardInput>,
    mut showing: ResMut<Showing>,
) {
    let chosen = chosen_scene(&keys).or_else(|| controls::take_scene(SCENES.len()));
    let mut step: isize = presses.read().map(|press| scene_step(press, &keys)).sum();
    if controls::take_next_scene() {
        step += 1;
    }
    let restart = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    let next = match (files::take_opened(), chosen, &showing.scene) {
        (Some(path), ..) => Choice::Opened(path),
        (None, Some(index), _) => Choice::Listed(index),
        (None, None, None) => Choice::Listed(0),
        (None, None, Some(shown)) if step != 0 => shown.stepped(step),
        (None, None, Some(shown)) if restart => shown.clone(),
        _ => return,
    };
    if let Some(path) = next.path() {
        // The Linux app has no time to show this.
        #[cfg(target_arch = "wasm32")]
        controls::show_problems(&format!("Loading {}…", next.title()));
        files::request(&path);
    }
    showing.scene = Some(next);
    showing.chosen += 1;
    showing.waiting = true;
    showing.again = false;
}

/// Opens files that are dropped on the window. Under Wayland, winit 0.30 doesn't tell about those.
#[cfg(not(target_arch = "wasm32"))]
fn open_dropped(mut drops: MessageReader<FileDragAndDrop>) {
    for drop in drops.read() {
        if let FileDragAndDrop::DroppedFile { path_buf, .. } = drop {
            files::open(path_buf);
        }
    }
}

/// Reads the file of the scene again when it is saved, for example by an export from Blender.
#[cfg(not(target_arch = "wasm32"))]
fn follow_changes(mut showing: ResMut<Showing>, mut watched: Local<(u32, Option<files::Watch>)>) {
    let path = || showing.scene.as_ref().and_then(Choice::path);
    if watched.0 != showing.chosen {
        *watched = (showing.chosen, path().as_deref().map(files::Watch::new));
    } else if let Some(watch) = &mut watched.1
        && watch.is_changed()
        && let Some(path) = path()
    {
        files::request(&path);
        showing.again = true;
    }
}

/// Puts the chosen scene in place of the one that is showing, once its file is there.
fn change_scene(
    mut showing: ResMut<Showing>,
    old: Query<Entity, With<SceneObject>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut simulation: ResMut<Simulation>,
    mut look: ResMut<SceneLook>,
    mut on_screen: ResMut<OnScreen>,
    mut flood: ResMut<Flood>,
    camera: Single<(Entity, &mut Pov)>,
    shine: Res<SkyShine>,
) {
    let arrived = files::take_arrived();
    let Some(scene) = &showing.scene else {
        return;
    };
    // The level in its file, which the towers don't have.
    let level = match (scene.path(), arrived) {
        (None, _) if showing.waiting => None,
        // Anything else was asked for before the player chose another scene.
        (Some(path), Some(file)) if file.path == path => {
            let level = file
                .contents
                .and_then(|bytes| Level::from_glb(&bytes).map_err(|problem| problem.to_string()));
            Some(level.map_err(|problem| format!("{} can't be read: {problem}", scene.title())))
        }
        _ => return,
    };
    if showing.again
        && let Some(Err(problem)) = &level
    {
        // Better to go on with the old version than with nothing.
        controls::show_problems(problem);
        return;
    }
    let mut fade_rule = scene.fade_rule();
    let title = scene.title();
    let keep_view = showing.again;
    showing.waiting = false;

    for entity in &old {
        commands.entity(entity).despawn();
    }
    on_screen.0.clear();
    let (camera, mut pov) = camera.into_inner();
    commands.entity(camera).remove::<EnvironmentMapLight>();
    if !keep_view {
        *pov = Pov::default();
    }

    let mut problems = Vec::new();
    *flood = Flood::default();
    (simulation.0, *look) = match level {
        None => {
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
            build_towers(&mut images)
        }
        Some(level) => {
            let mut level = level.unwrap_or_else(|problem| {
                let mut empty = Level::default();
                empty.problems.push(problem);
                empty
            });
            fade_rule = level.fade.change(fade_rule);
            let mut pictures = Pictures::of(&mut level);
            if level.visuals.iter().any(|visual| mirrors(&visual.surface)) {
                commands.entity(camera).insert(shine.light());
            }
            for visual in &level.visuals {
                let material = pictures.material(&visual.surface, &mut images);
                commands.spawn((
                    Mesh3d(meshes.add(visual_mesh(visual))),
                    MeshMaterial3d(materials.add(material)),
                    SceneObject,
                ));
            }
            info!(
                "{title}: {} carvable, {} solid, {} drawn as modelled",
                level.carvables.len(),
                level.solids.len(),
                level.visuals.len(),
            );
            problems.clone_from(&level.problems);
            if let Some((position, ahead)) = level.start
                && !keep_view
            {
                *pov = Pov::looking(position, ahead);
            }
            let spaces = std::mem::take(&mut level.water);
            let (simple, cell) = (level.simple_water, level.water_cell);
            let (physics, look) = build_level(level, &pictures, &mut images);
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
    // What the page's address says counts for more than either.
    simulation.0.fade_rule = controls::fade_rule().unwrap_or(fade_rule);
    controls::show_problems(&problems.join("\n"));
}

fn build_towers(images: &mut Assets<Image>) -> (Physics, SceneLook) {
    let mut physics = Physics::default();
    for [x, z, width, height, depth, turn] in TOWERS {
        physics.add_tower(x, z, Vec3::new(width, height, depth), turn);
    }
    let look = SceneLook {
        tints: TOWER_COLORS.map(Some).to_vec(),
        images: images.add(Stack::new(&Pictures::none()).image()),
        ..default()
    };
    (physics, look)
}

fn build_level(
    mut level: Level,
    pictures: &Pictures,
    images: &mut Assets<Image>,
) -> (Physics, SceneLook) {
    let mut look = SceneLook::default();
    let mut stack = Stack::new(pictures);
    let physics = Physics::from_level(&mut level);
    for carvable in level.carvables {
        look.tubes.push(if carvable.mesh.is_some() {
            Vec3::ZERO
        } else if carvable.finish == Finish::Stone {
            carvable.shape.size
        } else {
            tube(&carvable.shape, &level.cuts)
        });
        let surface = carvable.surface;
        let tint = if surface.is_own() {
            // Shards, dust and mirrors only know this one colour.
            coded_color(stack.average(&surface), Finish::Plain)
        } else {
            coded_color(surface.color, surface.finish)
        };
        look.tints.push(carvable.visible.then_some(tint));
        // Glass is glass all the way through, unless something else is asked for.
        let glass_in_glass = |inside: &Surface| {
            [surface, *inside].map(|s| (s.finish, s.is_own())) == [(Finish::Glass, false); 2]
        };
        let inside = carvable.inside.filter(|inside| !glass_in_glass(inside));
        look.surfaces.push([
            stack.add(&surface),
            inside.map_or(SurfaceUniform::NONE, |inside| stack.add(&inside)),
        ]);
        look.insides.push(inside.map(|inside| {
            // Other things have no mirror on the inside.
            let finish = match inside.finish {
                Finish::Glass => Finish::Plain,
                other => other,
            };
            coded_color(inside.color, finish)
        }));
    }
    look.images = images.add(stack.image());
    for visual in level.visuals {
        let Some(shape) = visual.mirrored else {
            continue;
        };
        look.mirrored.push(MirroredBox {
            centre: shape.centre.extend(0.0),
            half_size: (shape.size * 0.5).extend(0.0),
            rotation: Vec4::from(shape.rotation),
            color: stack.average(&visual.surface).extend(0.0),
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
        Finish::Wood => city::WOOD_ALPHA,
        Finish::Iron => city::IRON_ALPHA,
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

/// Whether the sky shows in something that is drawn as it was modelled.
fn mirrors(surface: &Surface) -> bool {
    surface.metallic > 0.0 || surface.roughness < 0.4
}

fn visual_mesh(visual: &Visual) -> Mesh {
    let mesh = plain_mesh(visual);
    if visual.uvs.is_empty() {
        return mesh;
    }
    let uvs: Vec<[f32; 2]> = visual.uvs.iter().map(Vec2::to_array).collect();
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents(visual))
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
}

/// Which way the images go across a mesh at each corner, for normal maps. The last part is the side on
/// which their upper edge is.
fn tangents(visual: &Visual) -> Vec<[f32; 4]> {
    let triangles = visual.positions.chunks_exact(3);
    let mut found = Vec::with_capacity(visual.positions.len());
    for ((p, uv), normals) in triangles
        .zip(visual.uvs.chunks_exact(3))
        .zip(visual.normals.chunks_exact(3))
    {
        let (a, b) = (p[1] - p[0], p[2] - p[0]);
        let (s, t) = (uv[1] - uv[0], uv[2] - uv[0]);
        let turned = s.perp_dot(t).signum();
        let across = (a * t.y - b * s.y) * turned;
        let up = -(b * s.x - a * t.x) * turned;
        for &normal in normals {
            let across = across.reject_from_normalized(normal);
            let across = across.normalize_or(normal.any_orthonormal_vector());
            let side = normal.cross(across).dot(up);
            found.push(
                across
                    .extend(if side < 0.0 { -1.0 } else { 1.0 })
                    .to_array(),
            );
        }
    }
    found
}

fn plain_mesh(visual: &Visual) -> Mesh {
    let normals: Vec<[f32; 3]> = visual.normals.iter().map(Vec3::to_array).collect();
    let positions: Vec<[f32; 3]> = visual.positions.iter().map(Vec3::to_array).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_go_across_and_up() {
        // Images start at their upper left corner, so v goes down.
        let mut visual = Visual {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![Vec2::Y, Vec2::ONE, Vec2::ZERO],
            surface: Surface::default(),
            mirrored: None,
        };
        assert_eq!(tangents(&visual), [[1.0, 0.0, 0.0, 1.0]; 3]);
        // Mirrored.
        visual.uvs = vec![Vec2::ONE, Vec2::Y, Vec2::X];
        assert_eq!(tangents(&visual), [[-1.0, 0.0, 0.0, -1.0]; 3]);
    }

    use bevy::input::ButtonState;

    fn press(key_code: KeyCode, typed: &str) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key: Key::Character(typed.into()),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn plus_and_minus_step_on_any_keyboard() {
        let mut keys = ButtonInput::default();
        // German, American and the number pad.
        for key in [KeyCode::BracketRight, KeyCode::Equal, KeyCode::NumpadAdd] {
            assert_eq!(scene_step(&press(key, "+"), &keys), 1);
        }
        for key in [KeyCode::Slash, KeyCode::Minus, KeyCode::NumpadSubtract] {
            assert_eq!(scene_step(&press(key, "-"), &keys), -1);
        }
        assert_eq!(scene_step(&press(KeyCode::Equal, "="), &keys), 0);
        let plus = press(KeyCode::NumpadAdd, "+");
        let held = KeyboardInput {
            repeat: true,
            ..plus.clone()
        };
        assert_eq!(scene_step(&held, &keys), 0);
        let released = KeyboardInput {
            state: ButtonState::Released,
            ..plus.clone()
        };
        assert_eq!(scene_step(&released, &keys), 0);
        keys.press(KeyCode::ControlLeft);
        assert_eq!(scene_step(&plus, &keys), 0);
        keys.release(KeyCode::ControlLeft);
        assert_eq!(scene_step(&plus, &keys), 0);
        keys.clear();
        assert_eq!(scene_step(&plus, &keys), 1);
    }

    #[test]
    fn steps_go_round_at_both_ends() {
        let last = SCENES.len() - 1;
        assert_eq!(stepped(0, 1), 1);
        assert_eq!(stepped(1, -1), 0);
        assert_eq!(stepped(0, -1), last);
        assert_eq!(stepped(last, 1), 0);
    }

    #[test]
    fn opened_files_come_before_the_first_scene() {
        let opened = Choice::Opened("/levels/mine.glb".into());
        assert_eq!(opened.stepped(1), Choice::Listed(0));
        assert_eq!(opened.stepped(-1), Choice::Listed(SCENES.len() - 1));
    }

    #[test]
    fn every_scene_has_a_file_that_can_be_read() {
        let paths = (0..SCENES.len()).filter_map(|index| Choice::Listed(index).path());
        for path in paths {
            let bytes = std::fs::read(&path).expect(&path);
            assert!(Level::from_glb(&bytes).is_ok(), "{path}");
        }
    }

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
