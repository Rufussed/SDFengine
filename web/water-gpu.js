// Runs `src/flip/water.wgsl` with WebGPU, for `src/flip/gpu.rs`. The game itself is drawn with WebGL,
// which can't do this kind of work, so results come back to the processor. There is one body of water
// at a time.

// Each program, and the buffers that it uses, by their binding numbers in the shader.
const PROGRAMS = {
  patch_walls: [0, 5, 6, 7, 11],
  clear: [0, 2, 10],
  fly: [0, 1, 5, 6, 7],
  scatter: [0, 1, 2, 5],
  average: [0, 2, 3, 5, 7, 8, 10],
  measure: [0, 2, 3, 4, 5, 7, 8, 10, 12],
  plan: [0, 2, 13],
  red: [0, 2, 4, 5, 8, 12],
  black: [0, 2, 4, 5, 8, 12],
  press: [0, 3, 4, 5, 10],
  gather: [0, 1, 2, 3],
  report: [0, 2, 4, 8, 9, 10],
  pick_loose: [0, 1, 2, 5, 8, 9],
};
const TOTALS = 32;    // Bytes.
const LOOSE = 6 * 4;  // For each loose particle, and for each wet cell.
const WET = 3 * 4;
const TILE = 4;
// Steps that can be on their way at once. Results take a few frames to come back, however fast the
// graphics chip is, and water that waited for them would play in slow motion.
const IN_FLIGHT = 4;

let chip;          // A promise of the device and its programs, which are kept from scene to scene.
let water;         // What belongs to the current water.
let state = "none";
let problem = "";
let chipName = "";

async function prepare(code) {
  if (!navigator.gpu) throw new Error("this browser has no WebGPU");
  const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) throw new Error("WebGPU doesn't support this graphics chip yet");
  const { vendor, architecture, description } = adapter.info ?? {};
  chipName = [vendor, architecture, description].filter(Boolean).join(" ") || "unnamed";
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

/** Starts on new water. `size` is in cells, and `particles` has 8 numbers for each. The last says how
 * many loose particles, wet cells and numbers in a patch there can be. */
export function water_start(code, [x, y, z], particles, [maxLoose, maxWet, patchWords]) {
  water_stop();
  state = "starting";
  const mine = water = {};
  const cells = x * y * z, count = particles.length / 8;
  const first = particles.slice();
  chip ??= prepare(code);
  chip.then(({ device, programs }) => {
    if (water !== mine) return;
    const tiles = [x, y, z].reduce((n, side) => n * Math.ceil(side / TILE), 1);
    const points = [x, y, z].reduce((n, side) => n * (2 * side + 1), 1);
    const results = (maxLoose * LOOSE + maxWet * WET) / 4;
    // By their binding numbers.
    const words = [20, count * 8, cells * 9 + TOTALS / 4, cells * 6, cells, cells * 2, points, cells * 4,
      cells * 4, results, tiles, patchWords, maxWet * 2, 6];
    const usage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC;
    mine.buffers = words.map((words, i) => device.createBuffer({
      size: words * 4,
      usage: i === 0 ? GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST : i === 13 ? usage | GPUBufferUsage.INDIRECT : usage,
    }));
    // Results come back through these. `flying` has the steps that are on their way, oldest first.
    mine.free = Array.from({ length: IN_FLIGHT }, () => device.createBuffer({
      size: TOTALS + results * 4, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
    }));
    mine.flying = [];
    mine.groups = {};
    for (const [name, bindings] of Object.entries(PROGRAMS)) {
      mine.groups[name] = device.createBindGroup({
        layout: programs[name].getBindGroupLayout(0),
        entries: bindings.map((binding) => ({ binding, resource: { buffer: mine.buffers[binding] } })),
      });
    }
    // `expected` is how many wet cells to fetch, as nobody knows yet how many there will be.
    Object.assign(mine, { device, programs, cells, count, maxLoose, maxWet, expected: maxWet });
    device.queue.writeBuffer(mine.buffers[1], 0, first);
    device.queue.writeBuffer(mine.buffers[0], 0, new Int32Array([x, y, z]));
    if (state === "starting") state = "ready";
  }).catch((e) => {
    chip = undefined;
    if (water === mine) { state = "failed"; problem = e.message; }
  });
}

/** Lets go of the current water and its memory. */
export function water_stop() {
  const back = water?.flying?.map((step) => step.back) ?? [];
  for (const buffer of [...water?.buffers ?? [], ...water?.free ?? [], ...back]) buffer.destroy();
  water = undefined;
  state = "none";
}

/** "none", "starting", "ready" for steps, or "failed". */
export function water_state() { return state; }
/** How many steps are on their way, and whether the results of the oldest are here. */
export function water_flying() { return water?.flying?.length ?? 0; }
export function water_landed() { return water?.flying?.[0]?.landed ?? false; }
export function water_problem() { return problem; }
/** What the browser calls the graphics chip. */
export function water_chip() { return chipName; }

/** Changes the walls in a number of tiles. Only once a step can start. */
export function water_patch(count, data) {
  const { device, programs, groups, buffers } = water;
  device.queue.writeBuffer(buffers[11], 0, data);
  const encoder = device.createCommandEncoder();
  const pass = encoder.beginComputePass();
  pass.setPipeline(programs.patch_walls);
  pass.setBindGroup(0, groups.patch_walls);
  pass.dispatchWorkgroups((2 * TILE) ** 3 / 64, count);
  pass.end();
  device.queue.submit([encoder.finish()]);
}

/** Starts one step in these tiles, unless too many are on their way. `settings` is what the shader calls
 * that. */
export function water_step(settings, tiles, rounds) {
  const { device, programs, groups, buffers, free, flying, cells, count, maxLoose, expected } = water;
  const back = free.pop();
  if (!back) return;
  device.queue.writeBuffer(buffers[0], 0, settings);
  device.queue.writeBuffer(buffers[10], 0, tiles);
  const encoder = device.createCommandEncoder();
  encoder.clearBuffer(buffers[2], cells * 36, TOTALS);
  const pass = encoder.beginComputePass();
  const start = (name) => {
    pass.setPipeline(programs[name]);
    pass.setBindGroup(0, groups[name]);
  };
  const go = (name, ...counts) => {
    start(name);
    pass.dispatchWorkgroups(...counts);
  };
  // Every group makes 64 calls.
  const eachCell = [TILE ** 3 / 64, tiles.length];
  const eachParticle = [Math.ceil(count / 64)];
  go("clear", ...eachCell);
  go("fly", ...eachParticle);
  go("scatter", ...eachParticle);
  go("average", ...eachCell);
  go("measure", ...eachCell);
  go("plan", 1);
  for (let i = 0; i < rounds; i++) {
    start("red");
    pass.dispatchWorkgroupsIndirect(buffers[13], 0);
    start("black");
    pass.dispatchWorkgroupsIndirect(buffers[13], 12);
  }
  go("press", ...eachCell);
  go("gather", ...eachParticle);
  go("report", ...eachCell);
  go("pick_loose", ...eachParticle);
  pass.end();
  const bytes = maxLoose * LOOSE + expected * WET;
  encoder.copyBufferToBuffer(buffers[2], cells * 36, back, 0, TOTALS);
  encoder.copyBufferToBuffer(buffers[9], 0, back, TOTALS, bytes);
  device.queue.submit([encoder.finish()]);
  const step = { back, expected, bytes: TOTALS + bytes, landed: false };
  flying.push(step);
  back.mapAsync(GPUMapMode.READ, 0, step.bytes).then(() => { step.landed = true; }, () => {});
}

/** Copies what the oldest step came to, which has to be here: the totals, and then the shader's
 * `results`. */
export function water_take(into) {
  const { back, expected, bytes } = water.flying.shift();
  const found = new Uint32Array(back.getMappedRange(0, bytes));
  into.set(found);
  // Some more than there were this time. If that isn't enough, the rest is left out for a step.
  const wet = found[6];
  into[6] = Math.min(wet, expected);
  water.expected = Math.min(water.maxWet, Math.ceil(wet * 1.5) + 4096);
  back.unmap();
  water.free.push(back);
}
