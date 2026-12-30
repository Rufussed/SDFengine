//! Runs the programs in `water.wgsl` on a graphics device, and fetches what they came to.
//!
//! This is all there is to know about wgpu in here, which works the same in a browser and in an app.
//! `gpu.rs` decides what to send, and makes sense of the results.

use super::{IN_FLIGHT, LOOSE_WORDS, MAX_NEW, PARTICLE_WORDS, State, TOTALS, WET_WORDS};
use crate::flip::tiles::TILE;
use glam::UVec3;
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
};
use wgpu::{BufferUsages, ComputePass, ErrorFilter};

/// Each program, and the buffers that it uses, by their binding numbers in the shader.
const PROGRAMS: [(&str, &[usize]); 14] = [
    ("patch_walls", &[0, 5, 6, 7, 11]),
    ("clear", &[0, 2, 10]),
    ("fly", &[0, 1, 5, 6, 7]),
    ("pour", &[0, 1, 2, 14]),
    ("scatter", &[0, 1, 2, 5]),
    ("average", &[0, 2, 3, 5, 7, 8, 10]),
    ("measure", &[0, 2, 3, 4, 5, 7, 8, 10, 12]),
    ("plan", &[0, 2, 13]),
    ("red", &[0, 2, 4, 5, 8, 12]),
    ("black", &[0, 2, 4, 5, 8, 12]),
    ("press", &[0, 3, 4, 5, 10]),
    ("gather", &[0, 1, 2, 3]),
    ("report", &[0, 2, 4, 8, 9, 10]),
    ("pick_loose", &[0, 1, 2, 5, 8, 9]),
];
/// Some of those buffers.
const SETTINGS: usize = 0;
const PARTICLES: usize = 1;
const SUMS: usize = 2;
const RESULTS: usize = 9;
const TILES: usize = 10;
const PATCHES: usize = 11;
const GROUPS: usize = 13;
const NEW: usize = 14;
/// Numbers for each cell in `sums`.
const SUM_WORDS: usize = 9;
/// Calls of a program that one group makes.
const GROUP: u32 = 64;
/// Bytes in a number.
const WORD: u64 = 4;

/// A graphics device that can do the work, usually the one that draws the game. Make one and keep it: the
/// programs on it are built for the first water, and then serve for all others.
#[derive(Clone)]
pub struct Chip {
    device: wgpu::Device,
    queue: wgpu::Queue,
    programs: Arc<OnceLock<Vec<wgpu::ComputePipeline>>>,
}

impl Chip {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self {
            device,
            queue,
            programs: Arc::default(),
        }
    }

    /// The programs, in the order of `PROGRAMS`.
    fn programs(&self) -> &[wgpu::ComputePipeline] {
        self.programs.get_or_init(|| {
            let shader = wgpu::include_wgsl!("../water.wgsl");
            let module = self.device.create_shader_module(shader);
            let build = |&(name, _): &(&str, _)| {
                self.device
                    .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                        label: Some(name),
                        layout: None,
                        module: &module,
                        entry_point: Some(name),
                        compilation_options: Default::default(),
                        cache: None,
                    })
            };
            PROGRAMS.iter().map(build).collect()
        })
    }
}

/// Resolves to what went wrong, if anything did.
type Check = Pin<Box<dyn Future<Output = Option<String>> + Send>>;

/// The water on the graphics chip.
pub struct Tank {
    chip: Chip,
    /// By their binding numbers in the shader.
    buffers: Vec<wgpu::Buffer>,
    /// What each program works on, in the order of `PROGRAMS`.
    groups: Vec<wgpu::BindGroup>,
    /// Results come back through these, when they aren't in `flying`.
    free: Vec<wgpu::Buffer>,
    /// The steps that are on their way, oldest first.
    flying: Vec<Step>,
    cells: usize,
    particles: usize,
    max_loose: usize,
    max_wet: usize,
    /// How many wet cells to fetch, as nobody knows yet how many there will be.
    expected: usize,
    /// Whether the chip can do this, until it is known. Only locked to make it shareable.
    check: Mutex<Option<Check>>,
    state: State,
}

struct Step {
    back: wgpu::Buffer,
    /// How many wet cells were asked for.
    expected: usize,
    landed: Arc<AtomicBool>,
}

impl Tank {
    /// Starts on new water. `size` is in cells, and `particles` has 8 numbers for each. The last says how
    /// many loose particles, wet cells and numbers in a patch there can be.
    pub fn new(
        chip: &Chip,
        size: UVec3,
        particles: &[f32],
        [max_loose, max_wet, patch_words]: [usize; 3],
    ) -> Self {
        let device = &chip.device;
        // Whatever is wrong shows up here, and the processor takes over. Without these, it would count
        // as a mistake in the game that owns the device.
        let memory = device.push_error_scope(ErrorFilter::OutOfMemory);
        let mistakes = device.push_error_scope(ErrorFilter::Validation);

        let product = |sides: UVec3| sides.element_product() as usize;
        let cells = product(size);
        let count = particles.len() / PARTICLE_WORDS;
        let results = max_loose * LOOSE_WORDS + max_wet * WET_WORDS;
        // Numbers in each buffer, by its binding number.
        let words = [
            20,
            count * PARTICLE_WORDS,
            cells * SUM_WORDS + TOTALS,
            cells * 6,
            cells,
            cells * 2,
            product(size * 2 + 1),
            cells * 4,
            cells * 4,
            results,
            product(size.map(|side| side.div_ceil(TILE))),
            patch_words,
            max_wet * 2,
            6,
            MAX_NEW * PARTICLE_WORDS,
        ];
        let storage = BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC;
        let make = |(binding, words): (usize, usize)| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("water"),
                size: words as u64 * WORD,
                usage: match binding {
                    SETTINGS => BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                    GROUPS => storage | BufferUsages::INDIRECT,
                    _ => storage,
                },
                mapped_at_creation: false,
            })
        };
        let buffers: Vec<_> = words.into_iter().enumerate().map(make).collect();
        let make_back = |_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("water results"),
                size: (TOTALS + results) as u64 * WORD,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let free = (0..IN_FLIGHT).map(make_back).collect();
        let connect = |((name, bindings), program): (&(&str, &[usize]), &wgpu::ComputePipeline)| {
            let entries: Vec<_> = bindings
                .iter()
                .map(|&binding| wgpu::BindGroupEntry {
                    binding: binding as u32,
                    resource: buffers[binding].as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(name),
                layout: &program.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        let groups = PROGRAMS.iter().zip(chip.programs()).map(connect).collect();
        chip.queue
            .write_buffer(&buffers[PARTICLES], 0, bytemuck::cast_slice(particles));
        // The walls are put in place before the first step, and need to know the size.
        let dims = size.to_array();
        chip.queue
            .write_buffer(&buffers[SETTINGS], 0, bytemuck::cast_slice(&dims));

        let (mistakes, memory) = (mistakes.pop(), memory.pop());
        let check = async move {
            let mistake = mistakes.await;
            let error = memory.await.or(mistake)?;
            Some(format!("the graphics chip can't do it ({error})"))
        };
        Self {
            chip: chip.clone(),
            buffers,
            groups,
            free,
            flying: Vec::new(),
            cells,
            particles: count,
            max_loose,
            max_wet,
            expected: max_wet,
            check: Mutex::new(Some(Box::pin(check))),
            state: State::Starting,
        }
    }

    pub fn state(&mut self) -> State {
        let check = self.check.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some(future) = check {
            // Asked again each time, so nothing has to wake up when it's done.
            let mut context = Context::from_waker(Waker::noop());
            if let Poll::Ready(problem) = future.as_mut().poll(&mut context) {
                *check = None;
                self.state = problem.map_or(State::Ready, State::Failed);
            }
        }
        if self.state == State::Ready && self.free.is_empty() && !self.landed() {
            return State::Busy;
        }
        self.state.clone()
    }

    /// How many steps are on their way.
    pub fn flying(&self) -> usize {
        self.flying.len()
    }

    /// Whether the results of the oldest step are here.
    pub fn landed(&self) -> bool {
        // Browsers do this by themselves. Elsewhere, someone has to ask. A device that is lost says so
        // to whoever owns it.
        _ = self.chip.device.poll(wgpu::PollType::Poll);
        let oldest = self.flying.first();
        oldest.is_some_and(|step| step.landed.load(Ordering::Acquire))
    }

    /// Changes the walls in a number of tiles. Only once a step can start.
    pub fn patch(&self, count: usize, words: &[u32]) {
        self.write(PATCHES, words);
        self.submit(|encoder| {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            self.go(
                &mut pass,
                "patch_walls",
                (2 * TILE).pow(3) / GROUP,
                count as u32,
            );
        });
    }

    /// Starts one step in these tiles, unless too many are on their way. `settings` is what the shader
    /// calls that, and `new` has 8 numbers for each particle that sources add.
    pub fn step(&mut self, settings: &[u32], tiles: &[u32], new: &[f32], rounds: usize) {
        let Some(back) = self.free.pop() else {
            return;
        };
        self.write(SETTINGS, settings);
        self.write(TILES, tiles);
        let has_new = !new.is_empty();
        if has_new {
            self.write(NEW, bytemuck::cast_slice(new));
        }
        let totals = (self.cells * SUM_WORDS) as u64 * WORD;
        let totals_size = TOTALS as u64 * WORD;
        let results_size = (self.max_loose * LOOSE_WORDS + self.expected * WET_WORDS) as u64 * WORD;
        self.submit(|encoder| {
            encoder.clear_buffer(&self.buffers[SUMS], totals, Some(totals_size));
            self.run_programs(encoder, tiles.len() as u32, has_new, rounds);
            encoder.copy_buffer_to_buffer(&self.buffers[SUMS], totals, &back, 0, Some(totals_size));
            encoder.copy_buffer_to_buffer(
                &self.buffers[RESULTS],
                0,
                &back,
                totals_size,
                Some(results_size),
            );
        });
        let landed = Arc::new(AtomicBool::new(false));
        let flag = landed.clone();
        back.map_async(
            wgpu::MapMode::Read,
            ..totals_size + results_size,
            move |result| flag.store(result.is_ok(), Ordering::Release),
        );
        self.flying.push(Step {
            back,
            expected: self.expected,
            landed,
        });
    }

    /// All the programs that make up a step.
    fn run_programs(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        tiles: u32,
        has_new: bool,
        rounds: usize,
    ) {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let pass = &mut pass;
        let each_cell = TILE.pow(3) / GROUP;
        let each_particle = (self.particles as u32).div_ceil(GROUP);
        self.go(pass, "clear", each_cell, tiles);
        self.go(pass, "fly", each_particle, 1);
        if has_new {
            self.go(pass, "pour", each_particle, 1);
        }
        self.go(pass, "scatter", each_particle, 1);
        self.go(pass, "average", each_cell, tiles);
        self.go(pass, "measure", each_cell, tiles);
        self.go(pass, "plan", 1, 1);
        // `plan` has worked out how many groups each colour takes.
        for _ in 0..rounds {
            self.choose(pass, "red");
            pass.dispatch_workgroups_indirect(&self.buffers[GROUPS], 0);
            self.choose(pass, "black");
            pass.dispatch_workgroups_indirect(&self.buffers[GROUPS], 3 * WORD);
        }
        self.go(pass, "press", each_cell, tiles);
        self.go(pass, "gather", each_particle, 1);
        self.go(pass, "report", each_cell, tiles);
        self.go(pass, "pick_loose", each_particle, 1);
    }

    /// Copies what the oldest step came to, which has to be here: the totals, and then the shader's
    /// `results`.
    pub fn take(&mut self, into: &mut [u32]) {
        let step = self.flying.remove(0);
        let words = TOTALS + self.max_loose * LOOSE_WORDS + step.expected * WET_WORDS;
        match step.back.get_mapped_range(..words as u64 * WORD) {
            Ok(found) => bytemuck::cast_slice_mut(&mut into[..words]).copy_from_slice(&found),
            // As if there was nothing. It can't happen to a step that has landed.
            Err(_) => into[..TOTALS].fill(0),
        }
        // Some more than there were this time. If that isn't enough, the rest is left out for a step.
        let wet = into[6] as usize;
        into[6] = wet.min(step.expected) as u32;
        self.expected = (wet * 3 / 2 + 4096).min(self.max_wet);
        step.back.unmap();
        self.free.push(step.back);
    }

    fn write(&self, buffer: usize, words: &[u32]) {
        self.chip
            .queue
            .write_buffer(&self.buffers[buffer], 0, bytemuck::cast_slice(words));
    }

    /// Hands over some work, right away.
    fn submit(&self, record: impl FnOnce(&mut wgpu::CommandEncoder)) {
        let mut encoder = self.chip.device.create_command_encoder(&Default::default());
        record(&mut encoder);
        self.chip.queue.submit([encoder.finish()]);
    }

    /// Makes this the program that runs next.
    fn choose(&self, pass: &mut ComputePass, name: &str) {
        let known = PROGRAMS.iter().position(|(n, _)| *n == name);
        let i = known.expect("only programs in the list are asked for");
        pass.set_pipeline(&self.chip.programs()[i]);
        pass.set_bind_group(0, &self.groups[i], &[]);
    }

    fn go(&self, pass: &mut ComputePass, name: &str, x: u32, y: u32) {
        self.choose(pass, name);
        pass.dispatch_workgroups(x, y, 1);
    }
}

impl Drop for Tank {
    /// Gives the memory back at once. A browser would take its time.
    fn drop(&mut self) {
        let back = self.flying.iter().map(|step| &step.back);
        for buffer in self.buffers.iter().chain(&self.free).chain(back) {
            buffer.destroy();
        }
    }
}
