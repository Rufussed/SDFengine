//! The scenes, and going from one to the next.

use crate::{
    attached::{Attachments, VisualMaterial},
    blood::Spilt,
    camera::{self, Pov},
    city::{self, OnScreen, SceneLook, SceneObject, Simulation},
    controls, facades,
    files::{self, OwnScene},
    ground::{self, Ground, MatteMaterial},
    lab,
    lamps::{self, Sun},
    render::{MirroredBox, MirroredGround},
    saved::Saved,
    settings::{SceneSettings, Settings},
    sky::{SkyShine, SkySun},
    substances::Substances,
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
use sdfengine_characters::CREATURES;
use sdfengine_core::{
    attached::Attached,
    chunks::Makeup,
    fade::FadeRule,
    flip::Flip,
    level::{BoxShape, Cut, Finish, Level, Visual},
    physics::World as Physics,
    surface::Surface,
    water_simple::Water,
};

/// In the castles, debris fades if it is less than half a block of 4 x 2 x 2 m, which is 16 cubic metres.
const CASTLES: FadeRule = FadeRule::under(8.0);
/// Whatever falls off a skyscraper is bigger. This still leaves the biggest lumps of rubble.
const SKYSCRAPERS: FadeRule = FadeRule::under(12.0);

/// The fade rules of the game's own scenes, by name, so that they can get other numbers. They count if the
/// file has none of its own.
///
/// The scenes themselves are the files in `assets/scenes` that are called like `scene02-skyscraper.glb`,
/// however many there are: [`files::own_scenes`] finds them. `docs/blender-naming.md` says how to make one.
/// Each is read when the scene opens, so changing one needs no new build.
///
/// The Next button goes through them in order, and then starts again. The number keys go straight to
/// one: 1 is the first.
fn fade_rule_of(name: &str) -> FadeRule {
    match name {
        "glass-towers" | "skyscraper" => SKYSCRAPERS,
        "castle-wall" | "castle" => CASTLES,
        _ => FadeRule::USUAL,
    }
}

pub struct ScenesPlugin;

impl Plugin for ScenesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Showing>().add_systems(
            Update,
            (choose_scene, change_cells, change_substances, change_scene)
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

/// The number of the scene that a number key was just pressed for.
fn chosen_scene(keys: &ButtonInput<KeyCode>) -> Option<usize> {
    let pressed = |&pair: &[KeyCode; 2]| keys.any_just_pressed(pair);
    Some(NUMBER_KEYS.iter().position(pressed)? + 1)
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
fn scene_step(press: &KeyboardInput, keys: &ButtonInput<KeyCode>) -> isize {
    if ctrl_held(keys) || press.repeat || !press.state.is_pressed() {
        return 0;
    }
    match &press.logical_key {
        Key::Character(typed) if typed == "+" => 1,
        Key::Character(typed) if typed == "-" => -1,
        _ => 0,
    }
}

/// The scene that is this many further, going round at both ends. `scenes` are those that there are, in
/// order. The one that is showing may be gone by now, and an opened file isn't one of them.
fn stepped<T: Ord + Clone>(scenes: &[T], shown: Option<&T>, step: isize) -> Option<T> {
    // Those before the one that is showing. From a gap, the next one is one step nearer.
    let before = scenes.partition_point(|scene| Some(scene) < shown);
    let in_gap = scenes.get(before) != shown;
    let place = before as isize + step - isize::from(in_gap && step > 0);
    let count = scenes.len() as isize;
    let place = place.checked_rem_euclid(count)?;
    scenes.get(place as usize).cloned()
}

/// One of the scenes that the game can show.
#[derive(Clone, PartialEq, Debug)]
enum Choice {
    /// One of the game's own.
    Listed(OwnScene),
    /// By the path of a file that the player opened.
    Opened(String),
}

impl Choice {
    /// The path of its file, for [`files::request`].
    fn path(&self) -> String {
        match self {
            Self::Listed(scene) => files::listed(&scene.file),
            Self::Opened(path) => path.clone(),
        }
    }

    /// The fade rule, unless its file has its own. An opened file that is called the same as one of the
    /// game's is taken for a new version of that.
    fn fade_rule(&self) -> FadeRule {
        match self {
            Self::Listed(scene) => fade_rule_of(scene.name()),
            Self::Opened(path) => OwnScene::from_file(files::name(path))
                .map_or(FadeRule::USUAL, |scene| fade_rule_of(scene.name())),
        }
    }

    /// What it is called in messages.
    fn title(&self) -> String {
        match self {
            Self::Listed(scene) if scene.name().is_empty() => format!("Scene {}", scene.number),
            Self::Listed(scene) => {
                format!("Scene {}, {}", scene.number, scene.name().replace('-', " "))
            }
            Self::Opened(path) => files::name(path).to_owned(),
        }
    }

    /// The name that its settings are saved under. It stays the same if the scene gets another number.
    fn key(&self) -> String {
        let of = |scene: &OwnScene| match scene.name() {
            "" => format!("scene {}", scene.number),
            name => name.to_owned(),
        };
        match self {
            Self::Listed(scene) => of(scene),
            Self::Opened(path) => {
                let file = files::name(path);
                OwnScene::from_file(file).map_or_else(
                    || file.strip_suffix(".glb").unwrap_or(file).to_owned(),
                    |scene| of(&scene),
                )
            }
        }
    }

    /// The scene that is this many further among these. An opened file comes before the first one.
    fn stepped(&self, scenes: &[OwnScene], step: isize) -> Option<Self> {
        let shown = match self {
            Self::Listed(scene) => Some(scene),
            Self::Opened(_) => None,
        };
        stepped(scenes, shown, step).map(Self::Listed)
    }
}

/// The scene that is showing, or on its way.
#[derive(Resource, Default)]
struct Showing {
    scene: Option<Choice>,
    /// How often one was chosen.
    chosen: u32,
    /// Whether what arrives is a new version of what is showing: of the file, or with other cells.
    again: bool,
    /// The one that was built last, and how many times as big as its own its cells were.
    built: Option<(Choice, f32)>,
}

/// The scene with this number, if there is one.
fn with_number(number: usize) -> Option<OwnScene> {
    let mut scenes = files::own_scenes().into_iter();
    scenes.find(|scene| scene.number == number)
}

/// Opens the first scene when the game starts, the next one when the page asks for it or + is
/// pressed, the one before for -, and any other when its number key is pressed. The key of the scene
/// that is showing starts it afresh, and so does Enter. The player can also open a file.
fn choose_scene(
    keys: Res<ButtonInput<KeyCode>>,
    mut presses: MessageReader<KeyboardInput>,
    mut showing: ResMut<Showing>,
) {
    // Keys and addresses without a scene do nothing.
    let chosen = chosen_scene(&keys)
        .or_else(controls::take_scene)
        .and_then(with_number);
    let mut step: isize = presses.read().map(|press| scene_step(press, &keys)).sum();
    if controls::take_next_scene() {
        step += 1;
    }
    let restart = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    let next = match (files::take_opened(), chosen, &showing.scene) {
        (Some(path), ..) => Choice::Opened(path),
        (None, Some(scene), _) => Choice::Listed(scene),
        (None, None, None) => match files::own_scenes().into_iter().next() {
            Some(first) => Choice::Listed(first),
            None => return,
        },
        // The files are looked up each time, so a new one takes part at once.
        (None, None, Some(shown)) if step != 0 => match shown.stepped(&files::own_scenes(), step) {
            Some(next) => next,
            None => return,
        },
        (None, None, Some(shown)) if restart => shown.clone(),
        _ => return,
    };
    // The Linux app has no time to show this.
    #[cfg(target_arch = "wasm32")]
    controls::show_problems(&format!("Loading {}…", next.title()));
    files::request(&next.path());
    showing.scene = Some(next);
    showing.chosen += 1;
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
    let path = || showing.scene.as_ref().map(Choice::path);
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

/// Asks for the scene once more after the player chose another cell size, as soon as the slider rests.
fn change_cells(
    mut showing: ResMut<Showing>,
    settings: Res<Settings>,
    time: Res<Time<Real>>,
    mut waited: Local<(f32, f32)>,
) {
    /// In seconds.
    const RESTS: f32 = 0.4;
    let wanted = settings.cell_factor();
    if waited.0 != wanted {
        *waited = (wanted, 0.0);
    }
    waited.1 += time.delta_secs();
    let Some((built, factor)) = &mut showing.built else {
        return;
    };
    if *factor == wanted || waited.1 < RESTS {
        return;
    }
    // Only once, even if the file is gone by now.
    *factor = wanted;
    let built = built.clone();
    if showing.scene.as_ref() == Some(&built) {
        files::request(&built.path());
        showing.again = true;
    }
}

/// Asks for the scene once more if a substance was changed in a way that a standing scene can't follow.
fn change_substances(mut showing: ResMut<Showing>, mut substances: ResMut<Substances>) {
    if substances.bypass_change_detection().take_rebuild()
        && let Some((built, _)) = &showing.built
        && showing.scene.as_ref() == Some(built)
    {
        files::request(&built.path());
        showing.again = true;
    }
}

/// Puts the chosen scene in place of the one that is showing, once its file is there.
fn change_scene(
    mut showing: ResMut<Showing>,
    (mut settings, mut saved, mut substances): (
        ResMut<Settings>,
        ResMut<Saved>,
        ResMut<Substances>,
    ),
    old: Query<Entity, With<SceneObject>>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut materials, mut mattes): (
        ResMut<Assets<StandardMaterial>>,
        ResMut<Assets<MatteMaterial>>,
    ),
    mut images: ResMut<Assets<Image>>,
    mut simulation: ResMut<Simulation>,
    mut look: ResMut<SceneLook>,
    mut on_screen: ResMut<OnScreen>,
    (mut flood, mut spilt, mut attachments): (ResMut<Flood>, ResMut<Spilt>, ResMut<Attachments>),
    camera: Single<(Entity, &mut Pov)>,
    sun: Single<(Entity, &mut DirectionalLight, &mut Transform), With<Sun>>,
    mut lab: ResMut<lab::LabState>,
    shine: Res<SkyShine>,
) {
    let arrived = files::take_arrived();
    let Some(scene) = showing.scene.clone() else {
        return;
    };
    // Anything else was asked for before the player chose another scene.
    let path = scene.path();
    let Some(file) = arrived.filter(|file| file.path == path) else {
        return;
    };
    // Starting the same scene again keeps what the player changed about it.
    let is_same = (showing.built.as_ref()).is_some_and(|(built, _)| *built == scene);
    let mut cell_factor = if is_same { settings.cell_factor() } else { 1.0 };
    let level = (file.contents).and_then(|bytes| {
        let level = Level::from_glb_with(&bytes, cell_factor, CREATURES)?;
        let own = SceneSettings {
            cell: level.own_cell,
            ..default()
        };
        let saved = saved.cell_of(&scene.key(), own);
        if is_same || saved == own.cell {
            return Ok(level);
        }
        // Only now is it known how big its own cells are.
        cell_factor = saved / own.cell;
        Level::from_glb_with(&bytes, cell_factor, CREATURES)
    });
    let level = level.map_err(|problem| format!("{} can't be read: {problem}", scene.title()));
    if showing.again
        && let Err(problem) = &level
    {
        // Better to go on with the old version than with nothing.
        controls::show_problems(problem);
        return;
    }
    let mut fade_rule = scene.fade_rule();
    let title = scene.title();
    let keep_view = showing.again;
    showing.built = Some((scene.clone(), cell_factor));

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
    *spilt = Spilt::default();
    let mut level = level.unwrap_or_else(|problem| {
        let mut empty = Level::default();
        empty.problems.push(problem);
        empty
    });
    substances.open_scene(&mut level, &saved, &scene.key(), is_same);
    fade_rule = level.fade.change(fade_rule);
    let mut pictures = Pictures::of(&mut level);
    let shiny = level.visuals.iter().any(|visual| mirrors(&visual.surface));
    if shiny {
        commands.entity(camera).insert(shine.light());
    }
    // In a scene with something shiny, the sky shows a little in everything.
    let mut material_of = |visual: &Visual| {
        let matte = MatteMaterial::of(&visual.surface).filter(|_| !shiny);
        if let Some(matte) = matte {
            VisualMaterial::Matte(mattes.add(matte))
        } else {
            let material = pictures.material(&visual.surface, &mut images);
            VisualMaterial::Standard(materials.add(material))
        }
    };
    let (sun, mut light, mut place) = sun.into_inner();
    (*light, *place) = lamps::sun(level.sun.as_ref());
    if level.sun.is_some() {
        commands.entity(sun).remove::<SkySun>();
    } else {
        commands.entity(sun).insert(SkySun);
    }
    for lamp in &level.lights {
        lamps::spawn(lamp, &mut commands);
    }
    let hanging = level.take_attached();
    let hanging_materials: Vec<_> = hanging.iter().map(&mut material_of).collect();
    let ground = ground::ground_among(&level.visuals);
    for (n, visual) in level.visuals.iter().enumerate() {
        let mut entity = commands.spawn((Mesh3d(meshes.add(visual_mesh(visual))), SceneObject));
        let material = material_of(visual);
        material.put_on(&mut entity);
        if ground == Some(n) && matches!(material, VisualMaterial::Matte(_)) {
            entity.insert(Ground);
        }
    }
    info!(
        "{title}: {} carvable, {} solid, {} drawn as modelled, {} attached, {} lamps",
        level.carvables.len(),
        level.solids.len(),
        level.visuals.len(),
        hanging.len(),
        level.lights.len(),
    );
    problems.clone_from(&level.problems);
    if let Some((position, ahead)) = level.start
        && !keep_view
    {
        *pov = Pov::looking(position, ahead);
    }
    let spaces = std::mem::take(&mut level.water);
    let sources = std::mem::take(&mut level.sources);
    let removers = std::mem::take(&mut level.removers);
    let (simple, water_cell) = (level.simple_water, level.water_cell);
    let own_cell = level.own_cell;
    let creatures = std::mem::take(&mut level.rig_parts);
    (simulation.0, *look) = build_level(level, &pictures, &mut images);
    let attached = Attached::new(hanging, &simulation.0);
    *attachments = Attachments::new(attached, hanging_materials, &mut commands, &mut meshes);
    let name = match &scene {
        Choice::Listed(scene) => scene.name(),
        Choice::Opened(_) => "",
    };
    lab.open(&mut simulation.0, &creatures, name, keep_view);
    if !spaces.is_empty() || !sources.is_empty() {
        let made = if simple {
            Water::new(&spaces, &simulation.0).map(|water| flood.simple = Some(water))
        } else {
            Flip::with_sources(&spaces, &sources, &removers, &simulation.0, water_cell)
                .map(|water| flood.complex = Some(water))
        };
        if let Err(problem) = made {
            problems.push(problem.into());
        }
    }
    // What the page's address says counts for more than either.
    simulation.0.fade_rule = controls::fade_rule().unwrap_or(fade_rule);
    // And what the player changed in the panel for more than all of them.
    let own = SceneSettings::of(own_cell, &simulation.0);
    saved.open_scene(&mut settings, &scene.key(), own, is_same);
    controls::show_problems(&problems.join("\n"));
}

fn build_level(
    mut level: Level,
    pictures: &Pictures,
    images: &mut Assets<Image>,
) -> (Physics, SceneLook) {
    let mut look = SceneLook::default();
    let mut stack = Stack::new(pictures);
    let physics = Physics::from_level(&mut level);
    look.outward = facades::outward_sides(&physics, level.carvables.len());
    look.makeups = vec![None; level.carvables.len()];
    for body in &physics.bodies {
        if let Some(makeup) = look.makeups.get_mut(body.tower as usize) {
            *makeup = Some(Makeup {
                substance: body.piece.substance,
                style: body.piece.style.inside,
            });
        }
    }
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
            // Dust and mirrors only know this one colour.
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
    let ground = ground::ground_among(&level.visuals);
    for (n, visual) in level.visuals.iter().enumerate() {
        if ground == Some(n)
            && let Some(slab) = &visual.slab
        {
            look.ground = MirroredGround::of(slab, stack.average(&visual.surface));
            continue;
        }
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
        Finish::Noise => city::NOISE_ALPHA,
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

pub fn visual_mesh(visual: &Visual) -> Mesh {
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
            flammable: 0.0,
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            uvs: vec![Vec2::Y, Vec2::ONE, Vec2::ZERO],
            surface: Surface::default(),
            mirrored: None,
            slab: None,
            attached_to: None,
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
        let numbers = [1, 2, 10, 11, 14];
        let from = |shown, step| stepped(&numbers, Some(&shown), step);
        assert_eq!(from(1, 1), Some(2));
        assert_eq!(from(2, -1), Some(1));
        assert_eq!(from(10, 1), Some(11));
        // Missing numbers are passed over.
        assert_eq!(from(11, 1), Some(14));
        assert_eq!(from(14, -1), Some(11));
        assert_eq!(from(14, 1), Some(1));
        assert_eq!(from(1, -1), Some(14));
        assert_eq!(from(1, 6), Some(2));
        // The file of the scene that is showing was taken away.
        assert_eq!(from(12, 1), Some(14));
        assert_eq!(from(12, -1), Some(11));
        assert_eq!(from(15, 1), Some(1));
        assert_eq!(stepped(&[], Some(&1), 1), None);
    }

    #[test]
    fn opened_files_come_before_the_first_scene() {
        let opened = Choice::Opened("/levels/mine.glb".into());
        let files = ["scene01-towers.glb", "scene2.glb", "scene03-castle.glb"];
        let scenes = files.map(|file| OwnScene::from_file(file).unwrap());
        let listed = |index: usize| Some(Choice::Listed(scenes[index].clone()));
        assert_eq!(opened.stepped(&scenes, 1), listed(0));
        assert_eq!(opened.stepped(&scenes, -1), listed(2));
    }

    #[test]
    fn new_versions_of_scenes_keep_their_fade_rule() {
        let rule = |path: &str| Choice::Opened(path.into()).fade_rule();
        assert_eq!(rule("/levels/scene03-castle-wall.glb"), CASTLES);
        assert_eq!(rule("/levels/castle.glb"), FadeRule::USUAL);
    }

    #[test]
    fn every_scene_has_a_file_that_can_be_read() {
        for number in 1..=10 {
            assert!(with_number(number).is_some(), "{number}");
        }
        for scene in files::own_scenes() {
            let path = Choice::Listed(scene).path();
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
                assert_eq!(chosen_scene(&keys), Some(index + 1));
                // Holding the key down doesn't load the scene again.
                keys.clear();
                assert_eq!(chosen_scene(&keys), None);
            }
        }
    }
}
