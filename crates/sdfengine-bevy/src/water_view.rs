//! Runs the water of a scene along with its physics, and shows it. There are two
//! kinds, and how they flow is in `water_simple.rs` and in `flip.rs`.

use crate::{
    pieces::{self},
    simulation::{self, SceneObject, Simulation},
    sky_image::SkyImage,
};
use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    light::NotShadowCaster,
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    platform::{collections::HashMap, time::Instant},
    prelude::*,
    render::{
        render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError},
        renderer::{RenderAdapterInfo, RenderDevice, RenderQueue},
    },
    shader::ShaderRef,
};
use sdfengine_core::{
    fingerprint::Print,
    flip::{self, Chip, Flip},
    physics::World,
    splashes::{Flight, Spill, Splashes},
    timing,
    water_jets::{self, Drop},
    water_simple::{self, Water},
    water_surface::{self, CHUNK, Surface},
};

const SHADER: &str = "embedded://sdfengine_bevy/water.wesl";

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "water.wesl");
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .init_resource::<Flood>()
            .init_resource::<SteadyWater>()
            .init_resource::<ChipName>()
            .add_message::<WaterReport>()
            .add_systems(Startup, (prepare_look, prepare_chip))
            .add_systems(
                FixedUpdate,
                (flow_splashes, flow_simple, flow_complex)
                    .chain()
                    .in_set(Flows)
                    .after(simulation::step),
            )
            .add_systems(
                Update,
                (draw_simple, draw_complex, draw_splashes).after(pieces::draw_pieces),
            )
            .add_systems(PostUpdate, show_haze);
    }
}

/// Has the processor move all water, at the same steps every time, however long that takes. Otherwise it depends on how
/// fast the computer is. Only counts for scenes that are opened after it was switched on.
#[derive(Resource, Default)]
pub struct SteadyWater(pub bool);

/// When the water moves.
#[derive(SystemSet, Clone, Debug, Hash, PartialEq, Eq)]
pub struct Flows;

/// The water in the current scene, if it has any.
#[derive(Resource, Default)]
pub struct Flood {
    pub simple: Option<Water>,
    /// The other kind. A scene has one or the other.
    pub complex: Option<Flip>,
    /// Whether the complex kind was handed to the graphics chip.
    handed_over: bool,
    /// Whether the complex kind moved since it was drawn.
    moved: bool,
    clock: Clock,
    /// Shown along with that.
    note: String,
    /// The entity that shows each chunk. They are removed with the rest of the scene.
    drawn: HashMap<usize, Entity>,
    /// The entity that shows the water in the air.
    jets: Option<Entity>,
    /// Time that passed since the water last moved, in seconds.
    waited: f32,
    /// When the processor is done resting from the last step.
    rested: Option<Instant>,
    /// Where something was cut in that time.
    changed: Vec<(Vec3, Vec3)>,
    /// Water that balls brought along, in any scene.
    pub splashes: Splashes,
    splash: SplashPicture,
}

/// What is on screen of the water that balls brought along, and when that moves.
#[derive(Default)]
struct SplashPicture {
    /// The entities that show the chunks of each pool, by its number.
    pools: HashMap<u32, HashMap<usize, Entity>>,
    jets: Option<Entity>,
    /// These are as in [`Flood`].
    moved: bool,
    waited: f32,
    rested: Option<Instant>,
    changed: Vec<(Vec3, Vec3)>,
}

impl Flood {
    /// A number for the state of all water, as in the engine's `fingerprint.rs`.
    pub fn print(&self) -> u32 {
        let mut print = Print::default();
        let pools = self.splashes.pools.iter().map(|(_, pool)| &pool.flip);
        let simple = self.simple.iter().map(Water::print);
        let complex = self.complex.iter().chain(pools).map(Flip::print);
        simple
            .chain(complex)
            .for_each(|own| print.whole(own.short()));
        print.short()
    }

    /// Whether there is any water at all.
    pub fn is_wet(&self) -> bool {
        self.simple.is_some() || self.complex.is_some() || !self.splashes.is_empty()
    }

    /// Moves a ball of water through the air, until it bursts or falls into the water of the scene.
    pub fn advance(&mut self, world: &World, flight: &mut Flight, dt: f32) {
        let (simple, complex) = (&self.simple, &self.complex);
        let is_water = |p| is_water(simple, complex, p);
        if let Some(spill) = self.splashes.advance(world, flight, dt, is_water) {
            self.spill(spill);
        }
    }

    /// Adds some water to that of the scene.
    fn spill(&mut self, (at, velocity, volume): Spill) {
        if let Some(water) = &mut self.complex {
            water.add(at, velocity, volume);
        } else if let Some(water) = &mut self.simple {
            water.add(at, volume);
        }
    }

    /// Takes away a little of the water next to a place on the surface of something. `out` is the way out of that,
    /// and `far` how far that way the water is at least. Returns whether there was any.
    pub fn use_up_beside(&mut self, at: Vec3, out: Vec3, far: f32) -> bool {
        let complex = self.complex.as_ref().map(|water| water.cell);
        let size = complex.or(self.simple.as_ref().map(|_| 0.5));
        // The cells of water next to a wall can be too full of that to count, so this looks a little further out as
        // well.
        let is_wet = size.is_some_and(|size| {
            let mut looks = [0.3, 0.9, 1.4].iter();
            looks.any(|cells| self.use_up(at + out * (far + cells * size)))
        });
        is_wet || self.splashes.use_up(at, out, far)
    }

    /// Takes away a little of the water at a point in the world. Returns whether there was any.
    pub fn use_up(&mut self, p: Vec3) -> bool {
        self.simple.as_mut().is_some_and(|water| water.use_up(p))
            || self.complex.as_mut().is_some_and(|water| water.use_up(p))
    }
}

/// How long the steps take. This is shown on screen, to find out how phones cope.
#[derive(Default)]
struct Clock {
    steps: u32,
    spent: f32,
    /// When the first of those steps was.
    since: Option<Instant>,
}

/// How long the processor leaves the water alone after a step, compared to how long that took. When
/// there is too much water for it, the water slows down, and not everything else.
const REST: f32 = 1.5;
/// Chunks of simple water whose mesh is rebuilt per frame, at most. The others wait for the next frame.
const MAX_REBUILDS: usize = 14;
/// How long the streaks of drops from a burst ball are, compared to those of other water.
const SPLASH_STREAKS: f32 = 0.35;
/// Loose particles that are drawn, at most.
const MAX_LOOSE: usize = 1500;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[bind_group_data(WaterKey)]
pub struct WaterMaterial {
    #[texture(0)]
    #[sampler(1)]
    sky: Handle<Image>,
    /// Whether it can be seen from below. Drops are closed all around, so nobody sees their back.
    from_below: bool,
}

/// What makes a difference to how water is drawn, and not just to its colours.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct WaterKey {
    from_below: bool,
}

impl From<&WaterMaterial> for WaterKey {
    fn from(material: &WaterMaterial) -> Self {
        Self {
            from_below: material.from_below,
        }
    }
}

impl Material for WaterMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Water hides the water behind it. Without this, every layer of a waterfall would show.
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.depth_write_enabled = Some(true);
        }
        if key.bind_group_data.from_below {
            descriptor.primitive.cull_mode = None;
        }
        Ok(())
    }
}

#[derive(Resource)]
pub struct WaterLook {
    surface: Handle<WaterMaterial>,
    pub drops: Handle<WaterMaterial>,
}

fn prepare_look(
    mut commands: Commands,
    mut materials: ResMut<Assets<WaterMaterial>>,
    sky: Res<SkyImage>,
) {
    let mut add = |from_below| {
        materials.add(WaterMaterial {
            sky: sky.0.clone(),
            from_below,
        })
    };
    commands.insert_resource(WaterLook {
        surface: add(true),
        drops: add(false),
    });
}

/// Colour of the haze under water, and how much of what is far away it hides, from 0 to 1.
const MURK: Color = Color::srgba(0.24, 0.55, 0.60, 0.65);
/// In how many metres it gets there, by about two thirds.
const CLEAR_FOR: f32 = 14.0;

/// The fog that a camera had above the water, while it is under it.
#[derive(Component)]
struct Above(DistanceFog);

/// Fills the view with haze while a camera is under water. `haze.wesl` tells it from the haze in the air
/// by its kind.
fn show_haze(
    flood: Res<Flood>,
    mut cameras: Query<(Entity, &Transform, &mut DistanceFog, Option<&Above>)>,
    mut commands: Commands,
) {
    for (camera, transform, mut fog, above) in &mut cameras {
        let at = transform.translation;
        let is_under = flood.simple.as_ref().is_some_and(|water| water.covers(at))
            || flood.complex.as_ref().is_some_and(|water| water.covers(at));
        if is_under == above.is_some() {
            continue;
        }
        if let Some(Above(above)) = above {
            *fog = above.clone();
            commands.entity(camera).remove::<Above>();
            continue;
        }
        let murk = DistanceFog {
            color: MURK,
            falloff: FogFalloff::Exponential {
                density: 1.0 / CLEAR_FOR,
            },
            ..default()
        };
        let above = std::mem::replace(&mut *fog, murk);
        commands.entity(camera).insert(Above(above));
    }
}

/// What the chip is called, for when it doesn't say so itself. Browsers tell the page, but not us. Goes in before `Startup`.
#[derive(Resource, Default)]
pub struct ChipName(pub String);

/// What the player may want to know about the water: how fast it is, and what is wrong with it.
#[derive(Message)]
pub struct WaterReport(pub String);

/// The graphics chip that draws the game, which also moves complex water.
#[derive(Resource)]
struct WaterChip {
    chip: Chip,
    /// Computers can have two of them, and the browser may have picked the slow one.
    name: String,
}

fn prepare_chip(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    info: Res<RenderAdapterInfo>,
    known: Res<ChipName>,
) {
    let name = if info.name.is_empty() {
        known.0.clone()
    } else {
        info.name.clone()
    };
    commands.insert_resource(WaterChip {
        chip: Chip::new(device.wgpu_device().clone(), (**queue).clone()),
        name,
    });
}

/// Adds something that looks like water. It still needs a mesh.
fn show(commands: &mut Commands, look: &Handle<WaterMaterial>) -> Entity {
    commands
        .spawn((
            MeshMaterial3d(look.clone()),
            Transform::default(),
            NotShadowCaster,
            SceneObject,
        ))
        .id()
}

pub fn to_mesh(surface: Surface) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, surface.positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, surface.normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, surface.uvs)
}

/// Moves simple water, less often than the physics runs.
fn flow_simple(mut flood: ResMut<Flood>, mut simulation: ResMut<Simulation>, time: Res<Time>) {
    let _time = timing::span("water");
    let flood = &mut *flood;
    let Some(water) = &mut flood.simple else {
        return;
    };
    flood.changed.append(&mut simulation.0.changed);
    flood.waited += time.delta_secs();
    // The small allowance keeps rounding from adding a step now and then.
    if flood.waited < 1.0 / water_simple::RATE - 1e-3 {
        return;
    }
    flood.waited = 0.0;
    let spray = water.step(&simulation.0, &std::mem::take(&mut flood.changed));
    simulation.0.effects.extend(spray);
}

/// Rebuilds the meshes of the chunks in which simple water moved.
fn draw_simple(
    mut flood: ResMut<Flood>,
    look: Res<WaterLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let _time = timing::span("picture: water");
    let flood = &mut *flood;
    let Some(water) = &mut flood.simple else {
        return;
    };
    let mut set = |commands: &mut Commands, entity: Entity, surface: Surface| {
        let mesh = Mesh3d(meshes.add(to_mesh(surface)));
        commands.entity(entity).insert(mesh);
    };
    // The first time, everything has to be there at once.
    let limit = if flood.drawn.is_empty() {
        usize::MAX
    } else {
        MAX_REBUILDS
    };
    for chunk in water.take_dirty(limit) {
        let surface = water.surface(chunk);
        if surface.positions.is_empty() {
            if let Some(entity) = flood.drawn.remove(&chunk) {
                commands.entity(entity).despawn();
            }
            continue;
        }
        let entity = flood.drawn.entry(chunk);
        let entity = *entity.or_insert_with(|| show(&mut commands, &look.surface));
        set(&mut commands, entity, surface);
    }

    // Drops move every frame. The physics runs more often than the water, so this is smooth.
    if !water.drops.is_empty() {
        let entity = *flood
            .jets
            .get_or_insert_with(|| show(&mut commands, &look.drops));
        let surface = water_jets::build(&water.drops, flood.waited);
        set(&mut commands, entity, surface);
    } else if let Some(entity) = flood.jets.take() {
        commands.entity(entity).despawn();
    }
}

/// Moves complex water, also less often than the physics runs.
fn flow_complex(
    mut flood: ResMut<Flood>,
    mut simulation: ResMut<Simulation>,
    (chip, steady): (Res<WaterChip>, Res<SteadyWater>),
    mut reports: MessageWriter<WaterReport>,
    time: Res<Time>,
) {
    let _time = timing::span("water");
    let flood = &mut *flood;
    let Some(water) = &mut flood.complex else {
        return;
    };
    if !flood.handed_over && !steady.0 {
        flood.handed_over = true;
        water.move_to_gpu(&chip.chip);
    }
    flood.changed.append(&mut simulation.0.changed);
    flood.waited += time.delta_secs();
    if flood.waited < 1.0 / flip::RATE - 1e-3 {
        return;
    }
    let busy = water.is_gpu_busy().unwrap_or_else(|problem| {
        flood.note = format!("\nThe processor does the work, because {problem}.");
        reports.write(WaterReport(flood.note.trim().into()));
        false
    });
    let resting = flood.rested.is_some_and(|end| Instant::now() < end);
    if busy || resting && !water.is_on_gpu() && !steady.0 {
        return;
    }
    // What is left counts for the next step, or it would come too late.
    flood.waited = (flood.waited - 1.0 / flip::RATE).clamp(0.0, 1.0 / flip::RATE);
    let start = Instant::now();
    let changed = std::mem::take(&mut flood.changed);
    let steps = if water.is_on_gpu() {
        water.step_on_gpu(&mut simulation.0, &changed)
    } else {
        u32::from(water.step(&mut simulation.0, &changed))
    };
    if steps == 0 {
        return;
    }
    flood.rested = Some(start + start.elapsed().mul_f32(1.0 + REST));
    flood.moved = true;
    let clock = &mut flood.clock;
    clock.since.get_or_insert(start);
    clock.spent += start.elapsed().as_secs_f32() * 1000.0;
    clock.steps += steps;
    if clock.steps >= flip::RATE as u32 {
        let per_second =
            clock.steps as f32 / clock.since.map_or(1.0, |t| t.elapsed().as_secs_f32());
        let place = if water.is_on_gpu() {
            format!("Water on the graphics chip ({})", chip.name)
        } else {
            "Water on the processor".into()
        };
        reports.write(WaterReport(format!(
            "{place}: {} particles, {:.1} ms per step of the processor's time, {per_second:.0} steps a second{}",
            water.count(),
            clock.spent / clock.steps as f32,
            flood.note,
        )));
        *clock = Clock::default();
    }
}

/// Shows complex water, and what flies out of it.
fn draw_complex(
    mut flood: ResMut<Flood>,
    look: Res<WaterLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let _time = timing::span("picture: water");
    let flood = &mut *flood;
    let Some(water) = &flood.complex else {
        return;
    };
    let mut brush = Brush {
        look: &look,
        commands: &mut commands,
        meshes: &mut meshes,
    };
    if flood.moved || flood.drawn.is_empty() {
        flood.moved = false;
        brush.draw_surface(water, &mut flood.drawn);
    }
    let ahead = if water.is_asleep() { 0.0 } else { flood.waited };
    brush.draw_drops(&loose_drops(water), ahead, &mut flood.jets);
}

/// What it takes to put water on screen.
struct Brush<'a, 'w, 's> {
    look: &'a WaterLook,
    commands: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
}

impl Brush<'_, '_, '_> {
    fn set(&mut self, entity: Entity, surface: Surface) {
        let mesh = Mesh3d(self.meshes.add(to_mesh(surface)));
        self.commands.entity(entity).insert(mesh);
    }

    /// Rebuilds the surface of complex water, one mesh for each chunk.
    fn draw_surface(&mut self, water: &Flip, drawn: &mut HashMap<usize, Entity>) {
        let chunks = water.dims.map(|d| d.div_ceil(CHUNK));
        for n in 0..chunks.element_product() {
            let chunk = UVec3::new(
                n % chunks.x,
                n / (chunks.x * chunks.z),
                n / chunks.x % chunks.z,
            );
            let start = (chunk * CHUNK).as_ivec3() - water_surface::RIM;
            let first = water.origin + (start.as_vec3() + 0.5) * water.cell;
            let surface = water
                .samples(start)
                .map(|samples| water_surface::build(samples, first, water.cell))
                .filter(|surface| !surface.positions.is_empty());
            let n = n as usize;
            if let Some(surface) = surface {
                let entity = drawn.entry(n);
                let entity = *entity.or_insert_with(|| show(self.commands, &self.look.surface));
                self.set(entity, surface);
            } else if let Some(entity) = drawn.remove(&n) {
                self.commands.entity(entity).despawn();
            }
        }
    }

    /// Draws drops as streaks, `ahead` seconds from their last step.
    fn draw_drops(&mut self, drops: &[Drop], ahead: f32, jets: &mut Option<Entity>) {
        if !drops.is_empty() {
            let entity = *jets.get_or_insert_with(|| show(self.commands, &self.look.drops));
            self.set(entity, water_jets::build(drops, ahead));
        } else if let Some(entity) = jets.take() {
            self.commands.entity(entity).despawn();
        }
    }
}

/// The particles of complex water that fly on their own, or some of them that stand for the rest.
fn loose_drops(water: &Flip) -> Vec<Drop> {
    let every = water.loose().count().div_ceil(MAX_LOOSE).max(1);
    let loose = water.loose().step_by(every);
    loose
        .map(|(position, velocity)| Drop {
            position,
            velocity,
            volume: every as f32 / flip::PER_CELL * water.cell.powi(3),
            age: 0.3,
        })
        .collect()
}

/// Moves the water of balls that burst. This goes before the water of the scene, which takes in what was cut.
fn flow_splashes(
    mut flood: ResMut<Flood>,
    mut simulation: ResMut<Simulation>,
    steady: Res<SteadyWater>,
    time: Res<Time>,
) {
    let _time = timing::span("water");
    let flood = &mut *flood;
    let world = &mut simulation.0;
    if flood.simple.is_none() && flood.complex.is_none() {
        // Nobody else will.
        flood.splash.changed.append(&mut world.changed);
    } else {
        flood.splash.changed.extend_from_slice(&world.changed);
    }
    if flood.splashes.is_empty() {
        flood.splash.changed.clear();
        flood.splash.waited = 0.0;
        return;
    }
    let step = 1.0 / flip::RATE;
    flood.splash.waited += time.delta_secs();
    let resting = (flood.splash.rested).is_some_and(|end| Instant::now() < end);
    if flood.splash.waited < step - 1e-3 || resting && !steady.0 {
        return;
    }
    flood.splash.waited = (flood.splash.waited - step).clamp(0.0, step);
    let start = Instant::now();
    let changed = std::mem::take(&mut flood.splash.changed);
    let (simple, complex) = (&flood.simple, &flood.complex);
    let spilt = (flood.splashes).step(world, &changed, |p| is_water(simple, complex, p));
    flood.splash.rested = Some(start + start.elapsed().mul_f32(1.0 + REST));
    flood.splash.moved = true;
    for spill in spilt {
        flood.spill(spill);
    }
}

fn is_water(simple: &Option<Water>, complex: &Option<Flip>, p: Vec3) -> bool {
    simple.as_ref().is_some_and(|water| water.covers(p))
        || complex.as_ref().is_some_and(|water| water.covers(p))
}

/// Shows the water of balls that burst.
fn draw_splashes(
    mut flood: ResMut<Flood>,
    look: Res<WaterLook>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let _time = timing::span("picture: water");
    let flood = &mut *flood;
    let (splashes, picture) = (&flood.splashes, &mut flood.splash);
    if splashes.is_empty() && picture.pools.is_empty() && picture.jets.is_none() {
        return;
    }
    let mut brush = Brush {
        look: &look,
        commands: &mut commands,
        meshes: &mut meshes,
    };
    picture.pools.retain(|id, drawn| {
        let is_there = splashes.pools.iter().any(|(other, _)| other == id);
        if !is_there {
            for entity in drawn.values() {
                brush.commands.entity(*entity).despawn();
            }
        }
        is_there
    });
    if std::mem::take(&mut picture.moved) {
        for (id, pool) in &splashes.pools {
            brush.draw_surface(&pool.flip, picture.pools.entry(*id).or_default());
        }
    }
    let loose = splashes.pools.iter();
    let mut drops: Vec<Drop> = loose
        .flat_map(|(_, pool)| loose_drops(&pool.flip))
        .collect();
    drops.extend(splashes.drops.iter().map(|drop| Drop { ..*drop }));
    // These are faster than most water, and would look like needles if their streaks were as long.
    for drop in &mut drops {
        drop.position += drop.velocity * picture.waited;
        drop.velocity *= SPLASH_STREAKS;
    }
    brush.draw_drops(&drops, 0.0, &mut picture.jets);
}
