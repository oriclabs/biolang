#!/usr/bin/env node
// The browser Workbench runs BioLang through the npm package's worker
// (biolang/worker), the same one pages use. Its files are plain ES modules,
// copied beside the WebAssembly module the Workbench serves (public/wasm/),
// so the browser loads them as they are and no bundler rewrites them. Both
// are build output and are not committed. Runs before `dev` and `build`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const npm = path.resolve(here, "..", "..", "npm");
const out = path.resolve(here, "..", "public", "wasm", "npm");

// The worker's module graph: worker.js on the page, worker-runtime.js in the worker.
const FILES = [
  "worker.js", "worker-runtime.js", "worker-wire.js", "browser.js", "session.js",
  "dsl.js", "objects.js", "values.js", "generated-builtins.js", "version.js", "somer.js",
];

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
for (const file of FILES) fs.copyFileSync(path.join(npm, file), path.join(out, file));
console.log(`Copied the npm worker (${FILES.length} files) to ${path.relative(process.cwd(), out)}`);
