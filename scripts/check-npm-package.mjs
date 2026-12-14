#!/usr/bin/env node
/** Guard the one-payload npm layout after scripts/build-npm.mjs runs. */
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const npmRoot = path.join(root, "npm");
const packageJson = JSON.parse(readFileSync(path.join(npmRoot, "package.json"), "utf8"));
const required = "wasm/bl_wasm_bg.wasm";
const forbidden = ["pkg-node/bl_wasm_bg.wasm", "pkg-web/bl_wasm_bg.wasm"];
const packageScopes = [
  ["pkg-node/package.json", "commonjs"],
  ["pkg-web/package.json", "module"],
];

for (const item of ["LICENSE", "THIRD_PARTY_NOTICES.md", "THIRD_PARTY_LICENSES.txt"]) {
  if (!packageJson.files.includes(item)) throw new Error(`npm files[] does not include ${item}`);
}
if (!packageJson.files.includes(required)) {
  throw new Error(`npm files[] does not include ${required}`);
}
for (const item of forbidden) {
  if (packageJson.files.includes(item) || existsSync(path.join(npmRoot, item))) {
    throw new Error(`duplicate WASM payload remains at ${item}`);
  }
}
if (!existsSync(path.join(npmRoot, required))) {
  throw new Error(`shared WASM payload is missing at ${required}; run npm run build`);
}
for (const [item, expectedType] of packageScopes) {
  if (!packageJson.files.includes(item)) {
    throw new Error(`npm files[] does not include the required ${item} package scope`);
  }
  const location = path.join(npmRoot, item);
  if (!existsSync(location)) {
    throw new Error(`required ${item} package scope is missing; run npm run build`);
  }
  const scope = JSON.parse(readFileSync(location, "utf8"));
  if (scope.type !== expectedType) {
    throw new Error(`${item} must declare type=${expectedType}, found ${scope.type ?? "missing"}`);
  }
}
if (existsSync(path.join(npmRoot, "pkg-bundler"))) {
  throw new Error("orphan npm/pkg-bundler output must not be retained");
}

const nodeGlue = readFileSync(path.join(npmRoot, "pkg-node", "bl_wasm.js"), "utf8");
const webGlue = readFileSync(path.join(npmRoot, "pkg-web", "bl_wasm.js"), "utf8");
if (!nodeGlue.includes("../wasm/bl_wasm_bg.wasm")) {
  throw new Error("Node loader does not reference the shared WASM payload");
}
if (!webGlue.includes("../wasm/bl_wasm_bg.wasm")) {
  throw new Error("browser loader does not reference the shared WASM payload");
}

// The runtime is this version's, with the functions the package lists: not one
// left from an earlier build.
const runtime = createRequire(import.meta.url)(path.join(npmRoot, "pkg-node", "bl_wasm.js"));
if (runtime.runtime_version() !== packageJson.version) {
  throw new Error(`the WASM is version ${runtime.runtime_version()}, the package ${packageJson.version}; run npm run build`);
}
const listed = JSON.parse(readFileSync(path.join(npmRoot, "wasm-builtins.json"), "utf8")).builtins.map(({ name }) => name);
const present = new Set(JSON.parse(runtime.list_builtins()).map(({ name }) => name));
const absent = listed.filter((name) => !present.delete(name));
if (absent.length || present.size) {
  throw new Error(
    `the WASM's functions are not those of wasm-builtins.json (missing: ${absent.join(", ") || "none"}; `
    + `more: ${[...present].join(", ") || "none"}); run npm run build, then npm run generate`,
  );
}

console.log("npm package layout contains one shared WASM payload and explicit Node/browser module scopes.");
