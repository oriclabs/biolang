#!/usr/bin/env node
/**
 * Build the browser runtime owned by the workbench and record what it was
 * built from. The module is not committed: CI, the workbench publisher and the
 * website publisher each run this script, and so does anyone who wants a local
 * workbench or site preview.
 *
 * There were three manual steps here and each one had been forgotten at least
 * once: run wasm-pack, copy the output to desktop/public/wasm, and remember
 * that the module needed rebuilding at all. The first two are what
 * check-generated.mjs polices; the third is what check-wasm-fresh.mjs polices.
 * Both gates exist because this was a sequence of commands in a comment.
 *
 * Now it is one command, and it writes the fingerprint that lets the check know
 * whether a later commit has invalidated the module.
 *
 * Usage:
 *   node scripts/build-wasm.mjs                     the full build, as before
 *   node scripts/build-wasm.mjs --target core       a build named in wasm-targets.json
 *   node scripts/build-wasm.mjs --all               every named build
 *   node scripts/build-wasm.mjs --list              list the named builds
 *   node scripts/build-wasm.mjs --features <a,b> --out <dir> [--name <n>]
 *                                                   a one-off feature set
 *
 * Each build uses its target's Cargo profile (wasm-release, link-time optimised
 * for speed, unless the target says wasm-small, optimised for size; --profile
 * picks one for a one-off build), and is labelled:
 * the module gets a `biolang-build` custom section (target, features,
 * version), and build-info.json beside it says the same. A page can read the
 * label before running anything with
 * WebAssembly.Module.customSections(module, "biolang-build"); the module's
 * build_info() export reports the groups it was compiled with.
 */

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { gzipSync } from "node:zlib";
import { fileURLToPath } from "node:url";

import { fingerprint } from "./lib/wasm-fingerprint.mjs";

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workbenchWasm = path.join(repositoryRoot, "desktop", "public", "wasm");
const { targets } = JSON.parse(readFileSync(path.join(repositoryRoot, "wasm-targets.json"), "utf8"));
const version = /^version\s*=\s*"([^"]+)"/m.exec(readFileSync(path.join(repositoryRoot, "Cargo.toml"), "utf8"))[1];

const args = process.argv.slice(2);
const option = (name) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};

if (args.includes("--list")) {
  for (const [name, target] of Object.entries(targets)) {
    console.log(`${name.padEnd(14)} ${target.description}\n${"".padEnd(14)} features: ${target.features.join(", ") || "(core only)"} -> ${target.out}`);
  }
  process.exit(0);
}

let builds;
if (option("--features") !== undefined || option("--out")) {
  if (!option("--out")) throw new Error("--features needs --out <dir>");
  builds = [{
    name: option("--name") ?? "custom",
    features: (option("--features") ?? "").split(",").map((f) => f.trim()).filter(Boolean),
    out: option("--out"),
    profile: option("--profile") ?? "wasm-release",
  }];
} else {
  const names = args.includes("--all")
    ? Object.keys(targets)
    : args.flatMap((a, i) => (args[i - 1] === "--target" ? [a] : []));
  for (const name of names) if (!targets[name]) throw new Error(`no WASM target ${name}; see --list`);
  builds = (names.length ? names : ["full"]).map((name) => ({ name, ...targets[name] }));
}

// A custom section: id 0, then the section size, the name and the payload,
// sizes as unsigned LEB128. Appending one at the end is valid WebAssembly.
function leb128(n) {
  const bytes = [];
  do {
    let byte = n & 0x7f;
    n >>>= 7;
    if (n) byte |= 0x80;
    bytes.push(byte);
  } while (n);
  return Buffer.from(bytes);
}
function customSection(name, payload) {
  const nameBytes = Buffer.from(name, "utf8");
  const body = Buffer.concat([leb128(nameBytes.length), nameBytes, payload]);
  return Buffer.concat([Buffer.from([0]), leb128(body.length), body]);
}

for (const build of builds) {
  const out = path.resolve(repositoryRoot, build.out);
  const full = build.features.includes("full");
  console.log(`Building the browser runtime: ${build.name} (${build.features.join(", ") || "core only"})...`);
  execFileSync(
    "wasm-pack",
    [
      "build",
      "crates/bl-wasm",
      "--target",
      "web",
      "--out-dir",
      path.relative(path.join(repositoryRoot, "crates", "bl-wasm"), out),
      "--no-typescript",
      "--profile",
      build.profile ?? "wasm-release",
      "--",
      "--no-default-features",
      "--features",
      ["console_error_panic_hook", ...build.features].join(","),
    ],
    { cwd: repositoryRoot, stdio: "inherit" },
  );

  const info = {
    target: build.name,
    version,
    features: build.features,
    profile: build.profile ?? "wasm-release",
    description: build.description ?? "",
    builtAt: new Date().toISOString(),
  };
  const wasmPath = path.join(out, "bl_wasm_bg.wasm");
  const module = Buffer.concat([
    readFileSync(wasmPath),
    customSection("biolang-build", Buffer.from(JSON.stringify(info), "utf8")),
  ]);
  writeFileSync(wasmPath, module);
  writeFileSync(path.join(out, "build-info.json"), `${JSON.stringify(info, null, 2)}\n`);
  console.log(
    `Built ${build.name} in ${path.relative(repositoryRoot, out)}: `
      + `${(module.length / 1e6).toFixed(2)} MB, ${(gzipSync(module, { level: 9 }).length / 1e6).toFixed(2)} MB gzipped${full ? "" : " (slim)"}.`,
  );
  if (build.fingerprint) recordFingerprint();
}

function recordFingerprint() {
  // The fingerprint lives beside the generated directory rather than inside it: wasm-pack
  // writes its own .gitignore into the out-dir on every build - a bare `*` -
  // so anything new in there is untrackable, and an exception added by hand is
  // destroyed by the next build.
  //
  mkdirSync(workbenchWasm, { recursive: true });

  const { hash, fileCount } = fingerprint(repositoryRoot);
  writeFileSync(
    path.join(repositoryRoot, "desktop", "public", "wasm-build-fingerprint.json"),
    `${JSON.stringify(
      {
        comment:
          "Written by scripts/build-wasm.mjs. Hash of the sources the committed "
          + "module was built from; scripts/check-wasm-fresh.mjs recomputes it to "
          + "detect a module that has fallen behind. Do not edit by hand.",
        sources: hash,
        fileCount,
        builtAt: new Date().toISOString(),
      },
      null,
      2,
    )}\n`,
  );
  console.log(`Recorded a fingerprint of ${fileCount} source files.`);
}
console.log("\nModules, their build-info.json and the fingerprint are build output and are not committed.");
