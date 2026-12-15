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
 * A second check compares every package's version with the workspace's
 * (check-versions.mjs), since nothing generates those.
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
import { versionProblems } from "./check-versions.mjs";
import { PACKAGE_NAMES } from "./lib/builtin-shapes.mjs";
import { COPIES } from "./copy-notices.mjs";

const execFileAsync = promisify(execFile);
const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const cli = process.env.BIOLANG_CLI
  ?? path.join(path.resolve(repositoryRoot, process.env.CARGO_TARGET_DIR ?? "target"), "debug", process.platform === "win32" ? "bl.exe" : "bl");

const run = (command, args, cwd = repositoryRoot) =>
  execFileAsync(command, args, { cwd, maxBuffer: 32 * 1024 * 1024 });

/**
 * Paths that differ from HEAD, staged or not, and those not in git at all: a
 * generated file that is new (a package's first methods) is as out of date
 * as a changed one until it is committed.
 */
async function dirtyPaths(paths) {
  const { stdout } = await run("git", ["diff", "HEAD", "--name-only", "--", ...paths]);
  const { stdout: untracked } = await run("git", ["ls-files", "--others", "--exclude-standard", "--", ...paths]);
  return `${stdout}\n${untracked}`.split("\n").map((line) => line.trim()).filter(Boolean);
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
// same metadata as the help index, so editors list every builtin, and the
// bundled packages' modules (apis.py, _packages.py), built from the package
// metadata the index step also writes. Regenerated after the index, from what
// it just wrote. Skipped under --version-only.
if (!versionOnly) {
  const stubs = ["crates/bl-py/python/biolang/__init__.pyi", "crates/bl-py/python/biolang/_packages.py",
    ...PACKAGE_NAMES.map((name) => `crates/bl-py/python/biolang/${name}.py`)];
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

// 1b2. What bl_help() shows in R (crates/bl-r/inst/builtins.tsv), likewise,
// and the bundled packages' functions bl$apis$ calls (inst/packages.tsv).
if (!versionOnly) {
  const help = ["crates/bl-r/inst/builtins.tsv", "crates/bl-r/inst/packages.tsv"];
  const dirtyBefore = await dirtyPaths(help);
  await run("node", ["scripts/generate-r-help.mjs"], repositoryRoot);
  const dirty = await dirtyPaths(help);
  if (dirty.length) {
    failures.push({
      what: "R help",
      fix: dirtyBefore.length
        ? "the help is regenerated from your working tree, which has uncommitted changes; commit it with its sources"
        : "node scripts/generate-r-help.mjs",
      files: dirty,
      corrected: true,
      fromWorkingTree: dirtyBefore.length > 0,
    });
  }
}

// 1c. The .NET, Go, Dart and React Native SDKs' builtin methods, built from
// the same metadata; their methods for the bundled packages' functions
// (session.Apis.NcbiGene), built from the package metadata; and their
// conformance tables from sdk/conformance/cases.json. Regenerated from the
// committed metadata without the CLI, so this runs under --version-only too:
// a push that edits only an SDK or the cases is caught. (Under
// --version-only the package metadata is not regenerated; the pre-push hook
// runs the full check when packages/ changes.)
{
  const methods = [
    "sdk/dotnet/BioLang/Builtins.g.cs",
    "sdk/dotnet/BioLang/Packages.g.cs",
    "sdk/dotnet/BioLang.Conformance/Methods.g.cs",
    "sdk/go/builtins_gen.go",
    "sdk/go/packages_gen.go",
    "sdk/go/methods_gen_test.go",
    "sdk/dart/lib/src/builtins.g.dart",
    "sdk/dart/lib/src/packages.g.dart",
    "sdk/dart/test/methods.g.dart",
    "sdk/react-native/src/builtins.g.ts",
    "sdk/react-native/src/packages.g.ts",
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

// 1c2. The help texts in the npm package's types. Which functions it has comes
// from the WebAssembly build, which check-js-builtins.mjs compares in CI.
{
  const types = ["npm/generated-builtins.js", "npm/generated-builtins.d.ts", "npm/generated-session-builtins.d.ts", "npm/wasm-builtins.json"];
  const dirtyBefore = await dirtyPaths(types);
  await run("node", ["scripts/generate-js-builtins.mjs", "--known-names"], repositoryRoot);
  const dirty = await dirtyPaths(types);
  if (dirty.length) {
    failures.push({
      what: "npm package types",
      fix: dirtyBefore.length
        ? "the types are regenerated from your working tree, which has uncommitted changes; commit them with their sources"
        : "node scripts/generate-js-builtins.mjs --known-names",
      files: dirty,
      corrected: true,
      fromWorkingTree: dirtyBefore.length > 0,
    });
  }
}

// 1d. The packages' copies of LICENSE and THIRD_PARTY_NOTICES.md.
{
  const copies = Object.keys(COPIES);
  await run("node", ["scripts/copy-notices.mjs"], repositoryRoot);
  const dirty = await dirtyPaths(copies);
  if (dirty.length) {
    failures.push({
      what: "licence and notice copies",
      fix: "node scripts/copy-notices.mjs",
      files: dirty,
      corrected: true,
    });
  }
}

// 2. Every package has the workspace's version (scripts/check-versions.mjs,
// which CI and the release workflows run too).
for (const { what, file, fix } of versionProblems({ root: repositoryRoot })) {
  failures.push({ what, fix, files: [file], corrected: false });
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
    ? "SDK builtin and package methods and licence copies are current, npm and SDK versions match the workspace, and every one-liner case has a matching recorded run. Help index and Python stubs not checked: this push touches none of their sources."
    : "Generated files are current: workbench help index, Python stubs and package modules, R help, SDK builtin and package methods, licence copies, npm and SDK versions, one-liner results and guide block results.",
);
