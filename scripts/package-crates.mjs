#!/usr/bin/env node
/**
 * The crates crates.io gets: the `biolang` crate (sdk/rust) and the engine
 * crates it is built from, in the order they must be published (each after
 * the ones it depends on).
 *
 *   node scripts/package-crates.mjs --order    # print the crate names, one a line
 *   node scripts/package-crates.mjs --stage    # copy packages/ into bl-embed
 *   node scripts/package-crates.mjs --check    # stage, pack each crate, check sizes
 *   node scripts/package-crates.mjs --verify   # stage, pack and build them together
 *
 * bl-embed compiles the packages a release ships beside `bl` (packages/)
 * into the engine (its build.rs). A crate can only carry files from its own
 * folder, so --stage copies each package's biolang.toml and .bl files into
 * crates/bl-embed/packages/, where build.rs looks first. The copy is not
 * committed (crates/bl-embed/.gitignore): it is made where the crates are packed (here and in the
 * release workflow), so that is the only place it could go stale.
 *
 * --check packs each crate without building it (`cargo package
 * --no-verify`), lists what it holds, and fails when a .crate is over the
 * 10 MB crates.io takes, or holds a test file. It needs no network beyond
 * the dependencies cargo resolves.
 *
 * --verify packs them all in one `cargo package` run, which builds each one
 * from its packed files against the others' (a local registry), as crates.io
 * would build it: a file the build needs and the crate left out fails here.
 * A full engine build, so slow; the release workflow runs it before it
 * publishes.
 */

import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/**
 * Dependency order, every crate after the ones it depends on: [the name
 * crates.io knows it by, its folder]. The engine crates are published with
 * a `biolang-` prefix; their folders, their keys in [workspace.dependencies]
 * and their library names (`bl_core::`) keep the short names.
 */
export const PUBLISHED = [
  ["biolang-bio-core", "crates/bio-core"],
  ["biolang-core", "crates/bl-core"],
  ["biolang-lexer", "crates/bl-lexer"],
  ["biolang-parser", "crates/bl-parser"],
  ["biolang-compiler", "crates/bl-compiler"],
  ["biolang-jit", "crates/bl-jit"],
  ["biolang-refs", "crates/bl-refs"],
  ["biolang-apis", "crates/bl-apis"],
  ["biolang-bio", "crates/bl-bio"],
  ["biolang-seurat-compat", "crates/bl-seurat-compat"],
  ["biolang-runtime", "crates/bl-runtime"],
  ["biolang-embed", "crates/bl-embed"],
  ["biolang", "sdk/rust"],
];
export const CRATES = PUBLISHED.map(([name]) => name);
const folderOf = new Map(PUBLISHED);

const LIMIT = 10 * 1024 * 1024;

/** Copies each package's manifest and BioLang files into crates/bl-embed/packages. */
export function stage() {
  const from = path.join(root, "packages");
  const to = path.join(root, "crates", "bl-embed", "packages");
  rmSync(to, { recursive: true, force: true });
  let files = 0;
  for (const name of readdirSync(from).sort()) {
    const dir = path.join(from, name);
    if (!statSync(dir).isDirectory() || !existsSync(path.join(dir, "biolang.toml"))) continue;
    const copy = (relative) => {
      mkdirSync(path.dirname(path.join(to, name, relative)), { recursive: true });
      cpSync(path.join(dir, relative), path.join(to, name, relative));
      files += 1;
    };
    copy("biolang.toml");
    const walk = (relative) => {
      for (const entry of readdirSync(path.join(dir, relative), { withFileTypes: true })) {
        const child = path.join(relative, entry.name);
        if (entry.isDirectory()) walk(child);
        else if (entry.name.endsWith(".bl")) copy(child);
      }
    };
    if (existsSync(path.join(dir, "src"))) walk("src");
    // An entry outside src/ (none today) comes along too.
    const entry = readFileSync(path.join(dir, "biolang.toml"), "utf8").match(/^\s*entry\s*=\s*"([^"]+)"/m)?.[1];
    if (entry && !entry.startsWith("src/") && existsSync(path.join(dir, entry))) copy(entry);
  }
  return files;
}

const cargo = (args, options = {}) =>
  execFileSync("cargo", args, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024, ...options });

function check() {
  console.log(`staged ${stage()} package files in crates/bl-embed/packages`);
  // One run, so the crates resolve against each other rather than crates.io,
  // where they are not yet (or not at this version).
  const args = ["package", "--no-verify", "--allow-dirty", ...CRATES.flatMap((name) => ["-p", name])];
  cargo(args, { stdio: "inherit" });
  const version = readFileSync(path.join(root, "Cargo.toml"), "utf8")
    .split("[workspace.package]")[1].match(/^\s*version\s*=\s*"([^"]+)"/m)[1];
  const target = path.resolve(root, process.env.CARGO_TARGET_DIR ?? "target", "package");
  const problems = [];
  console.log("\ncrate                 files   unpacked    .crate");
  for (const name of CRATES) {
    const file = path.join(target, `${name}-${version}.crate`);
    const size = statSync(file).size;
    const listed = cargo(["package", "--list", "--allow-dirty", "-p", name]).split(/\r?\n/).filter(Boolean).map((f) => f.replace(/\\/g, "/"));
    const unpacked = listed.reduce((sum, relative) => {
      const on = path.join(root, folderOf.get(name), relative);
      return sum + (existsSync(on) ? statSync(on).size : 0);
    }, 0);
    const mb = (n) => `${(n / 1024 / 1024).toFixed(2)} MB`;
    console.log(`${name.padEnd(20)} ${String(listed.length).padStart(6)} ${mb(unpacked).padStart(10)} ${mb(size).padStart(9)}`);
    if (size > LIMIT) problems.push(`${name}: the .crate is ${mb(size)}, over crates.io's 10 MB`);
    const tests = listed.filter((f) => /^(tests|benches)\//.test(f));
    if (tests.length) problems.push(`${name}: packs ${tests.length} test files (${tests[0]}...)`);
    if (!listed.includes("LICENSE")) problems.push(`${name}: has no LICENSE`);
    if (name === "biolang-embed" && !listed.some((f) => f.startsWith("packages/"))) {
      problems.push("biolang-embed: packs no packages/ (was --stage run?)");
    }
  }
  if (problems.length) {
    for (const problem of problems) console.error(`${process.env.GITHUB_ACTIONS ? "::error::" : ""}${problem}`);
    process.exit(1);
  }
  console.log("\nEvery crate packs, under 10 MB, without tests.");
}

function verify() {
  console.log(`staged ${stage()} package files in crates/bl-embed/packages`);
  cargo(["package", "--allow-dirty", ...CRATES.flatMap((name) => ["-p", name])], { stdio: "inherit" });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const mode = process.argv[2];
  if (mode === "--order") console.log(CRATES.join("\n"));
  else if (mode === "--stage") console.log(`staged ${stage()} package files in crates/bl-embed/packages`);
  else if (mode === "--check") check();
  else if (mode === "--verify") verify();
  else {
    console.error("usage: package-crates.mjs --order | --stage | --check | --verify");
    process.exit(2);
  }
}
