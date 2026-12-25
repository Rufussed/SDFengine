// Runs `src/flip/water.wgsl` with WebGPU, for `src/flip/gpu.rs`. The game itself is drawn with WebGL,
// which can't do this kind of work, so results come back to the processor. There is one body of water
// at a time.

// Each program, and the buffers that it uses, by their binding numbers in the shader.
const PROGRAMS = {
  clear: [0, 2],
  fly: [0, 1, 5, 6, 7],
  scatter: [0, 1, 2, 5],
  average: [0, 2, 3, 5, 7, 8],
  measure: [0, 2, 3, 4, 5, 7, 8],
  red: [0, 4, 5, 8],
  black: [0, 4, 5, 8],
  press: [0, 3, 4, 5],
  gather: [0, 1, 2, 3],
  report: [0, 4, 8, 9],
  pick_loose: [0, 1, 2, 5, 8, 9],
};
const TOTALS = 16; // Bytes.

let chip;          // A promise of the device and its programs, which are kept from scene to scene.
let water;         // What belongs to the current water.
let state = "none";
let problem = "";

async function prepare(code) {
  if (!navigator.gpu) throw new Error("this browser has no WebGPU");
  const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) throw new Error("WebGPU doesn't support this graphics chip yet");
  const device = await adapter.requestDevice();
  const module = device.createShaderModule({ code });
  const programs = {};
  await Promise.all(Object.keys(PROGRAMS).map(async (entryPoint) => {
    programs[entryPoint] = await device.createComputePipelineAsync({ layout: "auto", compute: { module, entryPoint } });
  }));
  const fail = (message) => { chip = undefined; state = "failed"; problem = message; };
  device.lost.then((info) => fail("the graphics chip stopped: " + info.message));
  device.addEventListener("uncapturederror", (e) => fail(e.error.message));
  return { device, programs };
}

/** Starts on new water. `size` is in cells, and `particles` has 8 numbers for each. */
export function water_start(code, x, y, z, particles, maxLoose) {
  water_stop();
  state = "starting";
  const mine = water = { queue: [] };
  const cells = x * y * z, count = particles.length / 8;
  const first = particles.slice();
  chip ??= prepare(code);
  chip.then(({ device, programs }) => {
    if (water !== mine) return;
    const words = [16, count * 8, cells * 9 + 4, cells * 6, cells, cells * 2, (2 * x + 1) * (2 * y + 1) * (2 * z + 1), cells * 4, cells * 4, cells * 2 + maxLoose * 6];
    const usage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC;
    mine.buffers = words.map((words, i) => device.createBuffer({
      size: words * 4,
      usage: i === 0 ? GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST : usage,
    }));
    mine.back = device.createBuffer({ size: TOTALS + words[9] * 4, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
    mine.groups = {};
    for (const [name, bindings] of Object.entries(PROGRAMS)) {
      mine.groups[name] = device.createBindGroup({
        layout: programs[name].getBindGroupLayout(0),
        entries: bindings.map((binding) => ({ binding, resource: { buffer: mine.buffers[binding] } })),
      });
    }
    Object.assign(mine, { device, programs, cells, count, size: [x, y, z], resultWords: words[9] });
    device.queue.writeBuffer(mine.buffers[1], 0, first);
    for (const [buffer, at, data] of mine.queue) device.queue.writeBuffer(mine.buffers[buffer], at, data);
    mine.queue = [];
    if (state === "starting") state = "ready";
  }).catch((e) => {
    chip = undefined;
    if (water === mine) { state = "failed"; problem = e.message; }
  });
}

/** Lets go of the current water and its memory. */
export function water_stop() {
  for (const buffer of [...water?.buffers ?? [], water?.back]) buffer?.destroy();
  water = undefined;
  state = "none";
}

/** "none", "starting", "ready" for a step, "busy" with one, "done" with it, or "failed". */
export function water_state() { return state; }
export function water_problem() { return problem; }

/** Changes part of a buffer, starting at a number of bytes. */
export function water_write(buffer, at, data) {
  // The game's memory can move, so what has to wait is copied.
  if (water?.buffers) water.device.queue.writeBuffer(water.buffers[buffer], at, data);
  else water?.queue.push([buffer, at, data.slice()]);
}

/** Does one step. `settings` is what the shader calls that. */
export function water_step(settings, rounds) {
  const { device, programs, groups, buffers, back, cells, count, size, resultWords } = water;
  device.queue.writeBuffer(buffers[0], 0, settings);
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginComputePass();
  const go = (name, ...counts) => {
    pass.setPipeline(programs[name]);
    pass.setBindGroup(0, groups[name]);
    pass.dispatchWorkgroups(...counts);
  };
  // 64 at a time, in rows of 65536, because a single row can't be longer than 65535 groups.
  const eachCell = cells >= 65536 ? [1024, Math.ceil((cells + 1) / 65536)] : [Math.ceil((cells + 1) / 64)];
  const eachParticle = [Math.ceil(count / 64)];
  const half = [Math.ceil(size[0] / 16), Math.ceil(size[1] / 4), Math.ceil(size[2] / 4)];
  go("clear", ...eachCell);
  go("fly", ...eachParticle);
  go("scatter", ...eachParticle);
  go("average", ...eachCell);
  go("measure", ...eachCell);
  for (let i = 0; i < rounds; i++) {
    go("red", ...half);
    go("black", ...half);
  }
  go("press", ...eachCell);
  go("gather", ...eachParticle);
  go("report", ...eachCell);
  go("pick_loose", ...eachParticle);
  pass.end();
  encoder.copyBufferToBuffer(buffers[2], cells * 36, back, 0, TOTALS);
  encoder.copyBufferToBuffer(buffers[9], 0, back, TOTALS, resultWords * 4);
  device.queue.submit([encoder.finish()]);
  state = "busy";
  const mine = water;
  back.mapAsync(GPUMapMode.READ).then(() => {
    if (water === mine && state === "busy") state = "done";
  }, () => {});
}

/** Copies what the step came to: four totals, and then the shader's `results`. */
export function water_take(into) {
  into.set(new Uint32Array(water.back.getMappedRange()));
  water.back.unmap();
  state = "ready";
}
