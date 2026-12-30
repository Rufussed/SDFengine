// Shows on the page where the time of each frame goes, if the address has ?timings. Does nothing otherwise.
//
// It asks the graphics chip to note the time at the start and end of every pass that the game sends it,
// by standing between the game and the browser's WebGPU functions. The game itself knows nothing of this.
// What the game asks of the browser counts too, because some of that takes longer than drawing, and no pass
// shows it.
//
// Browsers round those times, and some have none to give. Then only the frame rate and the total are shown.

if (new URLSearchParams(location.search).has("timings") && navigator.gpu) (() => {

const REFRESH = 1000;
// Passes that can be timed in one submission. The rest are left out.
const MAX_PASSES = 128;
// What the passes are called on screen, by how the game's names for them start.
const NAMES = [
  ["shadow", "shadows"],
  ["main_opaque", "solid things"],
  ["main_transparent", "glass and water"],
  ["upscaling", "copying to the screen"],
  // The water is all that computes without a name.
  ["compute", "moving the water"],
];

const totals = new Map();
let working = 0, frames = 0, slowest = 0, last = 0, since = 0, waited = 0, waits = 0;

// How often the game did what is slow in some browsers.
let buffers = 0, groups = 0, draws = 0;

const add = (name, ms) => totals.set(name, (totals.get(name) ?? 0) + ms);
const nameOf = (label) => NAMES.find(([start]) => label.startsWith(start))?.[1] ?? "everything else";

// The device needs a feature for this that the game may not ask for.
const requestDevice = GPUAdapter.prototype.requestDevice;
GPUAdapter.prototype.requestDevice = async function (wanted = {}) {
  const features = new Set(wanted.requiredFeatures ?? []);
  if (this.features.has("timestamp-query")) features.add("timestamp-query");
  const device = await requestDevice.call(this, { ...wanted, requiredFeatures: [...features] });
  if (features.has("timestamp-query")) timePasses(device);
  timeSubmissions(device.queue);
  countCalls();
  return device;
};

function timePasses(device) {
  const createCommandEncoder = device.createCommandEncoder;
  const free = [];
  const make = () => {
    const size = MAX_PASSES * 16;
    return {
      times: device.createQuerySet({ type: "timestamp", count: MAX_PASSES * 2 }),
      found: device.createBuffer({ size, usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC }),
      back: device.createBuffer({ size, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ }),
    };
  };
  // What to read once each list of commands has run.
  const waiting = new WeakMap();

  device.createCommandEncoder = function (settings) {
    const encoder = createCommandEncoder.call(this, settings);
    let tools;
    const passes = [];
    for (const kind of ["beginRenderPass", "beginComputePass"]) {
      const begin = encoder[kind];
      encoder[kind] = (pass = {}) => {
        if (pass.timestampWrites || passes.length === MAX_PASSES) return begin.call(encoder, pass);
        tools ??= free.pop() ?? make();
        const n = passes.push(pass.label || (kind === "beginComputePass" ? "compute" : "")) - 1;
        const timestampWrites = { querySet: tools.times, beginningOfPassWriteIndex: 2 * n, endOfPassWriteIndex: 2 * n + 1 };
        return begin.call(encoder, { ...pass, timestampWrites });
      };
    }
    const finish = encoder.finish;
    encoder.finish = (settings) => {
      if (tools) {
        encoder.resolveQuerySet(tools.times, 0, passes.length * 2, tools.found, 0);
        encoder.copyBufferToBuffer(tools.found, 0, tools.back, 0, passes.length * 16);
      }
      const commands = finish.call(encoder, settings);
      if (tools) waiting.set(commands, { tools, passes });
      return commands;
    };
    return encoder;
  };

  const queue = device.queue;
  const submit = queue.submit;
  queue.submit = (lists) => {
    lists = [...lists];
    submit.call(queue, lists);
    for (const list of lists) {
      const timed = waiting.get(list);
      if (timed) read(timed).catch(() => {});
    }
  };
  const read = async ({ tools, passes }) => {
    await tools.back.mapAsync(GPUMapMode.READ);
    const times = new BigInt64Array(tools.back.getMappedRange());
    passes.forEach((label, n) => add(nameOf(label), Math.max(Number(times[2 * n + 1] - times[2 * n]) / 1e6, 0)));
    tools.back.unmap();
    free.push(tools);
  };
}

// How long the chip takes to finish what it gets, which every browser can tell.
function timeSubmissions(queue) {
  const submit = queue.submit;
  let asked = false;
  queue.submit = (lists) => {
    submit.call(queue, lists);
    if (asked) return;
    asked = true;
    // Once the whole frame is sent.
    queueMicrotask(async () => {
      const start = performance.now();
      asked = false;
      await queue.onSubmittedWorkDone();
      waited += performance.now() - start;
      waits++;
    });
  };
}

function countCalls() {
  const count = (kind, name, note) => {
    const call = kind.prototype[name];
    kind.prototype[name] = function (...all) { note(); return call.apply(this, all); };
  };
  count(GPUDevice, "createBuffer", () => buffers++);
  count(GPUDevice, "createBindGroup", () => groups++);
  for (const name of ["draw", "drawIndexed", "drawIndirect", "drawIndexedIndirect"]) count(GPURenderPassEncoder, name, () => draws++);
}

// One line for each thing that takes time, in milliseconds per frame.
const panel = document.createElement("div");
panel.id = "timings";
panel.style.cssText = "position:fixed;right:14px;top:112px;padding:8px 12px;border-radius:10px;background:#1b2a3acc;color:#fff;font:13px/1.5 ui-monospace,monospace;white-space:pre;pointer-events:none";
document.body.append(panel);

// The game does its work for a frame right after this script's own, and a message to oneself arrives once
// that is done.
const { port1, port2 } = new MessageChannel();
let began = 0;
port1.onmessage = () => { working += performance.now() - began; };

const frame = (now) => {
  requestAnimationFrame(frame);
  began = performance.now();
  port2.postMessage(0);
  if (last) {
    frames++;
    slowest = Math.max(slowest, now - last);
  }
  last = now;
  if (!since) since = now;
  if (now - since < REFRESH || !frames) return;
  const each = (ms) => (ms / frames).toFixed(1).padStart(6) + " ms ";
  const canvas = document.getElementById("game");
  const lines = [
    `${window.chipName?.() ?? ""}`,
    `${canvas.width} x ${canvas.height} pixels, sharpness ${Math.round(100 * (canvas.width / (innerWidth * devicePixelRatio)))}%`,
    `${(frames * 1000 / (now - since)).toFixed(0)} frames a second, slowest ${slowest.toFixed(0)} ms`,
    `${(waits ? waited / waits : 0).toFixed(1).padStart(6)} ms until the graphics chip is done`,
    each(working) + "of the processor's time",
    ...[...totals].sort((a, b) => b[1] - a[1]).map(([name, ms]) => each(ms) + name),
    `per frame: ${Math.round(draws / frames)} draw calls, ${Math.round(buffers / frames)} new buffers, ${Math.round(groups / frames)} bind groups`,
  ];
  panel.textContent = lines.join("\n");
  totals.clear();
  working = frames = slowest = waited = waits = buffers = groups = draws = 0;
  since = now;
};
requestAnimationFrame(frame);

})();
