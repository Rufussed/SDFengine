// Runs a program that was built for wasm32-wasip1 with the WebAssembly of Node, which is that of Chrome:
//
//   node tools/run_wasi.mjs <file.wasm> [arguments...]
//
// Paths have to be in the folder that this is started from.

import { readFile } from "node:fs/promises";
import { WASI } from "node:wasi";

const [path, ...args] = process.argv.slice(2);
const wasi = new WASI({ version: "preview1", args: [path, ...args], preopens: { ".": "." } });
const module = await WebAssembly.compile(await readFile(path));
wasi.start(await WebAssembly.instantiate(module, wasi.getImportObject()));
