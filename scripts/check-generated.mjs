#!/usr/bin/env node
/**
 * Regenerate every committed artifact and fail if that changed anything.
 *
 * The workbench help index is generated from sources elsewhere in this tree.
 *
 * Editing a source and forgetting its generated output is not a mistake the
 * ordinary gates can catch: `cargo test` and check-examples-run both pass, so
 * the tree looks green right up until CI regenerates and finds a diff. That is
 * how v1.2.0 was tagged with three stale artifacts at once, one of which would
 * have shipped a runtime two days older than the documentation describing it.
 *
 * A second check compares npm/package.json and the shared SDK version module
 * version against the workspace. Nothing generates those values, and the
 * manifest previously sat at 1.1.0 through two tagged releases.
 *
 * This runs the same regenerators CI runs and reports what moved. It rewrites
 * the files in place rather than diffing into a temp directory, so a failure
 * leaves the corrected output ready to commit.
 *
 * Wired up as a pre-push hook by .githooks/pre-push; `git push --no-verify`
 * skips it. Also runnable directly:
 *
 *   node scripts/check-generated.mjs
 */

import { execFile } from "node:child_process";
import { access, constants, readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const cli = process.env.BIOLANG_CLI
  ?? path.join(path.resolve(repositoryRoot, process.env.CARGO_TARGET_DIR ?? "target"), "debug", process.platform === "win32" ? "bl.exe" : "bl");

const run = (command, args, cwd = repositoryRoot) =>
  execFileAsync(command, args, { cwd, maxBuffer: 32 * 1024 * 1024 });

/** Paths that differ from HEAD, staged or not. */
async function dirtyPaths(paths) {
  const { stdout } = await run("git", ["diff", "HEAD", "--name-only", "--", ...paths]);
  return stdout.split("\n").map((line) => line.trim()).filter(Boolean);
}

/**
 * `--version-only` runs the package/SDK version comparisons and skips the help index.
 *
 * The pre-push hook passes it when the push touches none of the index's
 * sources. Regenerating costs a `bl metadata` call and a walk of every example
 * in the tree, and a push that changed none of those cannot have invalidated
 * it. The version check is three file reads, so it always runs.
 */
const versionOnly = process.argv.includes("--version-only");

const failures = [];

// 1. Workbench help index. Skipped under --version-only.
//
// Built from the packs and `bl metadata`. generate-help falls back
// to the committed metadata snapshot when the CLI is missing and still reports
// success, so an unbuilt binary would quietly produce a degraded index and this
// check would blame the wrong thing. Require the binary instead.
if (!versionOnly) {
  try {
    await access(cli, constants.X_OK);
  } catch {
    console.error(`Cannot verify the help index: ${cli} is not built.`);
    console.error("Run `cargo build -p bl-cli`, or set BIOLANG_CLI to a built binary.");
    process.exit(1);
  }
  // Whether the artifact was already modified before regenerating. If it was,
  // the difference below may belong to work in progress rather than to
  // anything being pushed, and saying "you forgot to regenerate" would send
  // the reader looking for a mistake they have not made.
  const dirtyBefore = await dirtyPaths(["desktop/src/generated"]);
  await run("node", ["scripts/generate-help.mjs"], path.join(repositoryRoot, "desktop"));
  const dirty = await dirtyPaths(["desktop/src/generated"]);
  if (dirty.length) {
    failures.push({
      what: "workbench help index",
      fix: dirtyBefore.length
        ? "the index is regenerated from your working tree, which has uncommitted changes to its sources; commit those and the index together"
        : "cd desktop && npm run generate:help",
      files: dirty,
      corrected: true,
      fromWorkingTree: dirtyBefore.length > 0,
    });
  }
}

// 1b. Python stubs (crates/bl-py/python/biolang/__init__.pyi), built from the
// same metadata as the help index, so editors list every builtin. Regenerated
// after the index, from what it just wrote. Skipped under --version-only.
if (!versionOnly) {
  const stubs = ["crates/bl-py/python/biolang/__init__.pyi"];
  const dirtyBefore = await dirtyPaths(stubs);
  await run("node", ["scripts/generate-python-stubs.mjs"], repositoryRoot);
  const dirty = await dirtyPaths(stubs);
  if (dirty.length) {
    failures.push({
      what: "Python stubs",
      fix: dirtyBefore.length
        ? "the stubs are regenerated from your working tree, which has uncommitted changes; commit them with their sources"
        : "node scripts/generate-python-stubs.mjs",
      files: dirty,
      corrected: true,
      fromWorkingTree: dirtyBefore.length > 0,
    });
  }
}

// 1c. The .NET, Go and Dart SDKs' builtin methods, built from the same
// metadata, and their conformance tables from sdk/conformance/cases.json.
// Regenerated from the committed metadata without the CLI, so this runs under
// --version-only too: a push that edits only an SDK or the cases is caught.
{
  const methods = [
    "sdk/dotnet/BioLang/Builtins.g.cs",
    "sdk/dotnet/BioLang.Conformance/Methods.g.cs",
    "sdk/go/builtins_gen.go",
    "sdk/go/methods_gen_test.go",
    "sdk/dart/lib/src/builtins.g.dart",
    "sdk/dart/test/methods.g.dart",
  ];
  const dirtyBefore = await dirtyPaths(methods);
  await run("node", ["scripts/generate-sdk-methods.mjs"], repositoryRoot);
  const dirty = await dirtyPaths(methods);
  if (dirty.length) {
    failures.push({
      what: "SDK builtin methods",
      fix: dirtyBefore.length
        ? "the methods are regenerated from your working tree, which has uncommitted changes; commit them with their sources"
        : "node scripts/generate-sdk-methods.mjs",
      files: dirty,
      corrected: true,
      fromWorkingTree: dirtyBefore.length > 0,
    });
  }
}

// 2. npm package and shared SDK versions.
//
// npm/package.json wraps the WASM module built from this workspace, so a
// version it does not share is a version that describes something else.
// Nothing synced them: release.yml fires on a v* tag and builds binaries, and
// the manifest is edited by hand. It sat at 1.1.0 through v1.2.0, v1.3.0 and
// the whole of 1.4.0, so `npm install biolang` advertised a release three
// behind the runtime inside it.
//
// Compared rather than rewritten. Which version is right is a release
// decision, and guessing it here would let a typo in either file silently
// rename the other.
{
  const [cargo, manifest, versionModule] = await Promise.all([
    readFile(path.join(repositoryRoot, "Cargo.toml"), "utf8"),
    readFile(path.join(repositoryRoot, "npm", "package.json"), "utf8"),
    readFile(path.join(repositoryRoot, "npm", "version.js"), "utf8"),
  ]);
  const workspaceVersion = cargo
    .split(/\[workspace\.package\]/)[1]
    ?.match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
  const npmVersion = JSON.parse(manifest).version;
  const sdkVersion = versionModule.match(/export const version\s*=\s*"([^"]+)"/)?.[1];
  if (!workspaceVersion) {
    failures.push({
      what: "workspace version",
      fix: "check that [workspace.package] in Cargo.toml still declares a version",
      files: ["Cargo.toml"],
      corrected: false,
    });
  } else if (workspaceVersion !== npmVersion) {
    failures.push({
      what: `npm package version (${npmVersion}) does not match the workspace (${workspaceVersion})`,
      fix: `set "version": "${workspaceVersion}" in npm/package.json, or correct Cargo.toml`,
      files: ["npm/package.json"],
      corrected: false,
    });
  } else if (sdkVersion !== npmVersion) {
    failures.push({
      what: `SDK version (${sdkVersion ?? "missing"}) does not match npm (${npmVersion})`,
      fix: `set version.js export const version to "${npmVersion}"`,
      files: ["npm/version.js"],
      corrected: false,
    });
  }

  // Every SDK carries the engine's version (crates/bl-ffi/README.md,
  // "Versions"). Python's comes from Cargo and Go's is its tag; these four are
  // written by hand.
  if (workspaceVersion) {
    const declared = [
      ["sdk/dotnet/BioLang/BioLang.csproj", /<Version>([^<]+)<\/Version>/],
      ["sdk/dart/pubspec.yaml", /^version:\s*(\S+)/m],
      ["crates/bl-r/DESCRIPTION", /^Version:\s*(\S+)/m],
      ["crates/bl-r/src/rust/Cargo.toml", /^version\s*=\s*"([^"]+)"/m],
    ];
    for (const [file, pattern] of declared) {
      const text = await readFile(path.join(repositoryRoot, file), "utf8");
      const found = text.match(pattern)?.[1];
      if (found !== workspaceVersion) {
        failures.push({
          what: `${file} version (${found ?? "missing"}) does not match the workspace (${workspaceVersion})`,
          fix: `set it to ${workspaceVersion}`,
          files: [file],
          corrected: false,
        });
      }
    }
  }
}

// 3. One-liner results.
//
// The site shows a case's Python and R only where results/oneliners.json says
// the correctness suite ran exactly that code and got BioLang's value
// (scripts/generate-equivalents.mjs). An edited or added row in cases.tsv
// without a fresh run would quietly lose its tabs, or, if the generator were
// ever less careful, show code nobody ran. So every row must have a recorded
// run of its current code, and that run must have matched. Two file reads, so
// it always runs.
{
  const casesFile = path.join("benchmarks", "correctness", "oneliners", "cases.tsv");
  const resultsFile = path.join("benchmarks", "correctness", "results", "oneliners.json");
  const [casesText, resultsText] = await Promise.all([
    readFile(path.join(repositoryRoot, casesFile), "utf8"),
    readFile(path.join(repositoryRoot, resultsFile), "utf8"),
  ]);
  let header = null;
  const cases = [];
  for (const line of casesText.split(/\r?\n/)) {
    if (!line.trim() || line.trimStart().startsWith("#")) continue;
    const parts = line.split("\t");
    if (!header) {
      header = parts;
      continue;
    }
    const row = Object.fromEntries(header.map((name, i) => [name, parts[i] ?? ""]));
    if (row.name && row.biolang) cases.push(row);
  }
  const recorded = new Map((JSON.parse(resultsText).results ?? []).map((r) => [r.name, r]));
  const matched = (verdict) => verdict === "PASS" || verdict === "DIFFER";
  const stale = [];
  for (const row of cases) {
    const result = recorded.get(row.name);
    const r = (row.r ?? "").trim();
    const current = result?.code
      && result.code.biolang === row.biolang
      && result.code.python === row.python
      && result.code.r === r;
    const passed = result && matched(result.vs_python) && (r ? matched(result.vs_r) : true);
    if (!current) stale.push(`${row.name} (not run as written)`);
    else if (!passed) stale.push(`${row.name} (did not match)`);
  }
  if (stale.length) {
    failures.push({
      what: `one-liner results: ${stale.join(", ")}`,
      fix: "fix the case if it did not match, then rerun the suite from benchmarks/correctness/oneliners: "
        + "python run_oneliners.py --sdk python,r --json ../results/oneliners.json --md ../results/oneliners.md "
        + "(needs bl, Python with BioPython and the biolang package, R with Biostrings, pwalign and the biolang package)",
      files: [resultsFile.replace(/\\/g, "/")],
      corrected: false,
    });
  }
}

// 4. Guide block results.
//
// The same rule for benchmarks/correctness/blocks/*.txt, the Python and R
// written beside the guides' own BioLang blocks: every entry must have a
// recorded run of its current code in results/blocks.json, and it must have
// passed. The parse is run_blocks.py's load_entries.
{
  const blocksDir = path.join(repositoryRoot, "benchmarks", "correctness", "blocks");
  const resultsFile = path.join("benchmarks", "correctness", "results", "blocks.json");
  const names = (await readdir(blocksDir).catch(() => [])).filter((f) => f.endsWith(".txt")).sort();
  if (names.length) {
    const entries = [];
    for (const name of names) {
      let entry = null;
      let section = null;
      for (const raw of (await readFile(path.join(blocksDir, name), "utf8")).split(/\r?\n/)) {
        if (raw.startsWith("@page ")) {
          if (entry) section = null;
          continue;
        }
        if (raw.startsWith("=== ")) {
          entry = { id: raw.slice(4).trim(), biolang: [], python: [], r: [] };
          entries.push(entry);
          section = null;
        } else if (raw.startsWith("--- ") && entry) {
          section = raw.slice(4).trim();
        } else if (entry && section) {
          entry[section].push(raw);
        }
      }
    }
    const trim = (lines) => lines.join("\n").replace(/^\n+|\n+$/g, "");
    const resultsText = await readFile(path.join(repositoryRoot, resultsFile), "utf8").catch(() => "{}");
    const recorded = new Map((JSON.parse(resultsText).blocks ?? []).map((b) => [b.id, b]));
    const stale = [];
    for (const entry of entries) {
      const result = recorded.get(entry.id);
      const code = { biolang: trim(entry.biolang), python: trim(entry.python), r: trim(entry.r) };
      const current = result?.code
        && ["biolang", "python", "r"].every((lang) => result.code[lang] === code[lang]);
      const passed = result
        && (code.python ? result.vs_python === "PASS" : true)
        && (code.r ? result.vs_r === "PASS" : true);
      if (!current) stale.push(`${entry.id} (not run as written)`);
      else if (!passed) stale.push(`${entry.id} (did not match)`);
    }
    if (stale.length) {
      failures.push({
        what: `guide block results: ${stale.join(", ")}`,
        fix: "fix the entry if it did not match, then rerun from benchmarks/correctness: "
          + "python blocks/run_blocks.py --json results/blocks.json --md results/blocks.md "
          + "(needs bl, Python with BioPython, R with Biostrings, and network to fetch biolang.dev/books/data)",
        files: [resultsFile.replace(/\\/g, "/")],
        corrected: false,
      });
    }
  }
}

if (failures.length) {
  console.error("\nGenerated files are out of date with their sources:\n");
  for (const failure of failures) {
    console.error(`  ${failure.what}`);
    for (const file of failure.files) console.error(`    ${file}`);
    console.error(`    fix: ${failure.fix}\n`);
  }
  // Named rather than counted. This used to read "the first two", which was
  // wrong whenever the corrected checks were not the first two to fail.
  const corrected = failures.filter((failure) => failure.corrected);
  if (corrected.length) {
    const names = corrected.map((failure) => failure.what).join(" and ");
    console.error(`Already corrected in your working tree - commit them: ${names}.`);
  }
  // Worth separating, because the two cases want different actions: one is a
  // step you skipped, the other is a push arriving in the middle of unrelated
  // work that happens to feed the same artifact.
  if (failures.some((failure) => failure.fromWorkingTree)) {
    console.error(
      "Note: the index was already modified before this check regenerated it,",
    );
    console.error(
      "so the difference may come from uncommitted work rather than from the",
    );
    console.error("commits being pushed.");
  }
  console.error("To push anyway: git push --no-verify\n");
  process.exit(1);
}

// Name what was actually checked. Reporting the help index as current when it
// was skipped would be the same kind of false pass this script exists to catch.
console.log(
  versionOnly
    ? "SDK builtin methods are current, npm and SDK versions match the workspace, and every one-liner case has a matching recorded run. Help index and Python stubs not checked: this push touches none of their sources."
    : "Generated files are current: workbench help index, Python stubs, SDK builtin methods, npm version, SDK versions, one-liner results and guide block results.",
);
